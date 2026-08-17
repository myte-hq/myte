use myte_dm::transcript::{
    AssistantContent, Message, ReasoningContent, ToolResultContent, Transcript, UserContent,
};
use ratatui::layout::Margin;
use ratatui::prelude::*;
use ratatui::widgets::{Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::state::AppState;
use crate::status::derive_status_lines;

pub fn render(frame: &mut Frame, state: &mut AppState) {
    let area = frame.area();
    let line_width = area.width.saturating_sub(2) as usize;

    // Use split('\n') instead of Text::from (which calls str::lines()).
    // str::lines() drops a trailing newline, so the cursor would land on
    // the wrong line when user_input ends with '\n'.
    let input_lines = wrap_and_tint(
        Text::from(
            state
                .user_input
                .split('\n')
                .map(Line::from)
                .collect::<Vec<_>>(),
        ),
        line_width,
        Style::default(),
    );
    let input_line_count = input_lines.len();
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);

    let status = derive_status_lines(state.session.active_campaign());
    let status_line_count = status.lines.len();

    let layout = Layout::new(
        Direction::Vertical,
        vec![
            Constraint::Max(2 + status_line_count as u16),
            Constraint::Fill(1),
            Constraint::Max(2 + input_line_count as u16),
        ],
    )
    .split(area);

    let [status_area, output_area, input_area] = *layout else {
        unreachable!()
    };

    let status_block = Paragraph::new(status).block(
        ratatui::widgets::Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(Color::Gray)),
    );

    frame.render_widget(status_block, status_area);

    let input_border_color = if state.is_streaming() {
        Color::Gray
    } else {
        Color::Blue
    };

    let input_block = Paragraph::new(Text::from(input_lines)).block(
        ratatui::widgets::Block::new()
            .borders(Borders::TOP | Borders::BOTTOM)
            .border_style(Style::default().fg(input_border_color)),
    );
    frame.render_widget(input_block, input_area);

    let cursor_y = input_area.y + 1 + input_line_count.saturating_sub(1) as u16;
    frame.set_cursor_position((last_line_width as u16, cursor_y));

    // --- Output area: single scrollable Paragraph ---
    let output_inner = output_area.inner(Margin::new(1, 0));
    let content_width = output_inner.width as usize;

    let mut all_lines: Vec<Line> = Vec::new();

    render_transcript(
        &mut all_lines,
        content_width,
        state.session.active_chat_history(),
    );
    render_transcript(&mut all_lines, content_width, &state.streaming);

    if let Some(msg) = state.streaming_status.displayed_message() {
        all_lines.push(Line::default());
        all_lines.push(Line::from(msg).fg(if state.streaming_status.is_error() {
            Color::Red
        } else {
            Color::Blue
        }));
    }

    if all_lines.is_empty() {
        all_lines.push(Line::from("Loaded templates:"));
        all_lines.extend(state.harness.list_loaded_templates().map(Line::from))
    }

    let combined = Text::from(all_lines);
    let total_height = combined.lines.len() as u16;

    let max_scroll = total_height.saturating_sub(output_inner.height);
    let scroll = &mut state.scroll;

    if scroll.sticky {
        scroll.offset = max_scroll;
    } else if scroll.offset >= max_scroll {
        scroll.sticky = true;
        scroll.offset = max_scroll;
    } else {
        scroll.offset = scroll.offset.min(max_scroll);
    }
    scroll.viewport_height = output_inner.height;

    frame.render_widget(
        Paragraph::new(combined).scroll((scroll.offset, 0)),
        output_inner,
    );
}

fn render_transcript<'a>(lines: &mut Vec<Line<'a>>, width: usize, transcript: &'a Transcript) {
    for message in transcript.messages.iter() {
        match message {
            Message::System { content } => {
                if !lines.is_empty() {
                    lines.push(Line::default());
                }
                lines.extend(wrap_and_tint(
                    tui_markdown::from_str(content),
                    width,
                    Style::default(),
                ));
            }
            Message::User { content } => {
                for item in content {
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    match item {
                        UserContent::Text { text } => {
                            lines.extend(box_lines(
                                tui_markdown::from_str(text),
                                width,
                                Style::default().bg(Color::Black),
                            ));
                        }
                        UserContent::ToolResult { result } => {
                            for item in &result.content {
                                match item {
                                    ToolResultContent::Text { text } => {
                                        // TODO: Render a different color on error - it's not
                                        // evident from the result content which results are errors...
                                        lines.extend(box_lines(
                                            Text::from(text.as_str()),
                                            width,
                                            Style::default().fg(Color::Yellow).bg(Color::Black),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Message::Assistant { id: _, content } => {
                for item in content {
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    match item {
                        AssistantContent::Text { text } => {
                            lines.extend(wrap_and_tint(
                                tui_markdown::from_str(text),
                                width,
                                Style::default(),
                            ));
                        }
                        AssistantContent::Reasoning { reasoning } => {
                            for item in &reasoning.content {
                                match item {
                                    ReasoningContent::Text { text, .. } => {
                                        lines.extend(wrap_and_tint(
                                            tui_markdown::from_str(text),
                                            width,
                                            Style::default().fg(Color::Gray),
                                        ));
                                    }
                                    ReasoningContent::Encrypted { .. } => {
                                        lines.push(
                                            Line::from("<Encrypted thinking>").fg(Color::Gray),
                                        );
                                    }
                                    ReasoningContent::Redacted { .. } => {
                                        lines.push(
                                            Line::from("<Redacted thinking>").fg(Color::Gray),
                                        );
                                    }
                                    ReasoningContent::Summary { summary } => {
                                        lines.push(Line::from(summary.as_str()).fg(Color::Gray));
                                    }
                                }
                            }
                        }
                        AssistantContent::ToolCall { tool_call } => {
                            lines.extend(wrap_and_tint(
                                Text::from(format!(
                                    "{}: {}",
                                    tool_call.function.name, tool_call.function.arguments
                                )),
                                width,
                                Style::default().fg(Color::Magenta),
                            ));
                        }
                    }
                }
            }
        };
    }
}

// ! AI Generated territory mostly. thread carefully
// (accomplishes text wrapping with markdown formatting, pure magic)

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
fn wrap_and_tint(text: Text, width: usize, base: Style) -> Vec<Line<'static>> {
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

fn box_lines(text: Text<'_>, width: usize, base: Style) -> Vec<Line<'static>> {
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
