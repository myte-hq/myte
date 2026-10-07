use std::collections::HashMap;

use myte_dm::message::{
    AssistantContent, Message, ReasoningContent, ToolResult, ToolResultContent, UserContent,
};
use myte_dm::tools::WorkerId;
use ratatui::prelude::*;
use ratatui::text::ToSpan;
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::action::Action;
use crate::state::streaming::FAILURE_MARKER;
use crate::state::{AppData, Effect, ScrollState, TextInputState};
use crate::ui::wrap::{bordered_lines, box_lines, wrap_and_tint};
use crate::ui::{MID_DOT, markdown};

const TOOL_BORDER: Style = Style::new().fg(Color::Gray);
const TOOL_CONTENT: Style = Style::new().fg(Color::DarkGray);

#[derive(Default)]
pub struct MainChat {
    pub input: TextInputState,
    pub scroll: ScrollState,
}

impl MainChat {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Submit => Some(Effect::SendMessage(self.input.text.to_string())),
            Action::Edit(edit) => {
                self.input.process(edit);
                None
            }
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData, focused: bool) {
        let input_lines = render_input_lines(&self.input.text, area.width as usize);

        let [chat_area, input_area] = Layout::new(
            Direction::Vertical,
            [
                Constraint::Fill(1),
                Constraint::Length(input_lines.len() as u16 + 1),
            ],
        )
        .areas(area);

        if focused {
            update_cursor_pos(frame, input_area, &input_lines);
        }
        let input_border_color = if focused && !data.streaming.is_streaming() {
            Color::Green
        } else {
            Color::Gray
        };
        frame.render_widget(
            build_input_field(input_lines, input_border_color),
            input_area,
        );

        render_chat(
            &mut self.scroll,
            frame,
            chat_area.inner(Margin::new(1, 0)),
            data,
            None,
        )
    }
}

fn update_cursor_pos(frame: &mut Frame, input_area: Rect, input_lines: &[Line<'_>]) {
    let last_line_width = input_lines.last().map(|l| l.width()).unwrap_or(0);
    let cursor_y = input_area.y + input_area.height.saturating_sub(1);
    // The input block borders top and bottom only, so the cursor column
    // needs the pane offset, no border offset.
    frame.set_cursor_position((input_area.x + last_line_width as u16, cursor_y));
}

pub struct WorkerChat {
    pub target: WorkerId,
    pub scroll: ScrollState,
}

impl WorkerChat {
    pub fn new(target: WorkerId) -> Self {
        Self {
            target,
            scroll: ScrollState::default(),
        }
    }

    pub fn on_action(&mut self, action: Action) -> Option<Effect> {
        match action {
            Action::Scroll(scroll) => {
                self.scroll.process(scroll);
                None
            }
            _ => None,
        }
    }

    pub fn render(&mut self, frame: &mut Frame, area: Rect, data: &AppData) {
        render_chat(&mut self.scroll, frame, area, data, Some(&self.target))
    }
}

#[allow(clippy::too_many_arguments)]
fn render_chat(
    scroll: &mut ScrollState,
    frame: &mut Frame,
    area: Rect,
    data: &AppData,
    target: Option<&WorkerId>,
) {
    let stable_msgs = data.session.active_chat(target);
    let streaming_msgs = data.streaming.active_chat(target);

    let messages = stable_msgs.into_iter().chain(streaming_msgs.iter());
    let transcript = render_transcript(
        messages,
        data.show_tool_calls,
        data.show_reasoning,
        area.width.into(),
    );

    scroll.readjust(area.height, transcript.len() as u16);

    frame.render_widget(build_pane(transcript, scroll), area);
}

fn build_pane<'a>(transcript: Vec<Line<'a>>, scroll: &ScrollState) -> impl Widget {
    Paragraph::new(Text::from(transcript)).scroll((scroll.offset, 0))
}

fn render_transcript<'a>(
    messages: impl IntoIterator<Item = &'a Message>,
    show_tool_calls: bool,
    show_reasoning: bool,
    width: usize,
) -> Vec<Line<'a>> {
    let messages: Vec<&'a Message> = messages.into_iter().collect();

    struct CallView<'a> {
        result: Option<&'a ToolResult>,
    }

    let mut index: HashMap<&'a str, usize> = HashMap::new();
    let mut calls: Vec<CallView<'a>> = Vec::new();

    // Pass 1a: find and mark tool calls
    for &message in &messages {
        let Message::Assistant { content, .. } = message else {
            continue;
        };
        for item in content {
            let AssistantContent::ToolCall { tool_call } = item else {
                continue;
            };
            let slot = calls.len();
            index.insert(&tool_call.internal_call_id, slot);
            calls.push(CallView { result: None });
        }
    }

    // Pass 1b: find and mark tool results
    for &message in &messages {
        let Message::User { content, .. } = message else {
            continue;
        };
        for item in content {
            let UserContent::ToolResult { result } = item else {
                continue;
            };
            if let Some(&slot) = index.get(result.internal_call_id.as_str()) {
                calls[slot].result = Some(result);
            }
        }
    }

    // Pass 2: render messages
    let mut lines = Vec::new();
    for message in messages.into_iter() {
        match message {
            Message::System { content } => {
                if !lines.is_empty() {
                    lines.push(Line::default());
                }
                lines.extend(wrap_and_tint(
                    markdown::render(content),
                    width,
                    Style::default(),
                ));
            }
            Message::User { content } => {
                for item in content {
                    // A paired result renders next to its tool call.
                    // Only orphans (no call in this transcript) render here.
                    if let UserContent::ToolResult { result } = item
                        && index.contains_key(result.internal_call_id.as_str())
                    {
                        continue;
                    }

                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }

                    match item {
                        UserContent::Text { text } => {
                            lines.extend(box_lines(
                                render_user_text(text),
                                width,
                                Style::default().bg(Color::Black),
                            ));
                        }
                        UserContent::ToolResult { result } => {
                            if show_tool_calls {
                                lines.extend(result_lines(result, width));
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
                                markdown::render(text),
                                width,
                                Style::default(),
                            ));
                        }
                        AssistantContent::Reasoning { reasoning } => {
                            if show_reasoning {
                                for item in &reasoning.content {
                                    match item {
                                        ReasoningContent::Text { text, .. } => {
                                            lines.extend(wrap_and_tint(
                                                markdown::render(text),
                                                width,
                                                Style::default().fg(Color::Gray).italic(),
                                            ));
                                        }
                                        ReasoningContent::Encrypted { .. } => {
                                            lines.push(
                                                Line::from("<Encrypted thinking>")
                                                    .fg(Color::Magenta)
                                                    .italic(),
                                            );
                                        }
                                        ReasoningContent::Redacted { .. } => {
                                            lines.push(
                                                Line::from("<Redacted thinking>")
                                                    .fg(Color::Magenta)
                                                    .italic(),
                                            );
                                        }
                                        ReasoningContent::Summary { summary } => {
                                            lines.push(
                                                Line::from(summary.as_str())
                                                    .fg(Color::Gray)
                                                    .bold()
                                                    .italic(),
                                            );
                                        }
                                    }
                                }
                            } else {
                                lines.push(Line::from("Thinking…").fg(Color::DarkGray).italic());
                            }
                        }
                        AssistantContent::ToolCall { tool_call } => {
                            let result = index
                                .get(tool_call.internal_call_id.as_str())
                                .and_then(|&s| calls[s].result);

                            let errored = result.is_some_and(|r| r.is_error);
                            let status = if result.is_some() {
                                if errored {
                                    Span::styled("Failed", Color::Red).bold()
                                } else {
                                    Span::styled("Done", Color::DarkGray)
                                }
                            } else {
                                Span::styled("Running…", Color::Yellow).bold()
                            };

                            let name_style = if errored {
                                Style::new().fg(Color::Red).add_modifier(Modifier::BOLD)
                            } else {
                                Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)
                            };

                            let label = vec![
                                "Tool call: ".gray().bold(),
                                Span::styled(tool_call.function.name.as_str(), name_style),
                                MID_DOT.to_span(),
                                status,
                            ];

                            if show_tool_calls {
                                lines.extend(bordered_lines(
                                    argument_text(&tool_call.function.arguments),
                                    width,
                                    Some(label),
                                    TOOL_BORDER,
                                    TOOL_CONTENT,
                                ));

                                // The result hugs its call: no blank line
                                // between the two frames.
                                if let Some(result) = result {
                                    lines.extend(result_lines(result, width));
                                }
                            } else {
                                // Keep showing a one-liner when show_tool_calls is off.
                                lines.push(Line::from(label))
                            }
                        }
                    }
                }
            }
        };
    }
    lines
}

/// Bordered rendering of a tool result.
/// Render user text as markdown, tinting a leading failure marker.
/// [`FAILURE_MARKER`] is stripped from the markdown source and re-added
/// as its own span, so wrap and box styles keep the tint: bold yellow
/// over the user-box base style.
fn render_user_text(text: &str) -> Text<'_> {
    let Some(rest) = text.strip_prefix(FAILURE_MARKER) else {
        return markdown::render(text);
    };
    let mut rendered = markdown::render(rest);
    if let Some(first) = rendered.lines.first_mut() {
        first.spans.insert(
            0,
            Span::styled(FAILURE_MARKER, Style::new().bold().fg(Color::Yellow)),
        );
    }
    rendered
}

fn result_lines(result: &ToolResult, width: usize) -> Vec<Line<'static>> {
    let style = if result.is_error {
        Style::new().fg(Color::Red)
    } else {
        TOOL_BORDER
    };
    let mut lines = Vec::new();
    for item in &result.content {
        match item {
            ToolResultContent::Text { text } => {
                lines.extend(bordered_lines(
                    markdown::render(text),
                    width,
                    Some(vec![Span::styled("Result", style.bold())]),
                    style,
                    TOOL_CONTENT,
                ));
            }
        }
    }
    lines
}

/// Tool-call arguments as display text.
fn argument_text(args: &serde_json::Value) -> Text<'static> {
    match args {
        // Streaming case: arguments is the raw partial buffer wrapped as a
        // JSON string. Try to parse it as real JSON; if it parses, render
        // the parsed form. If not (partial), show the raw text so the user
        // sees live progress instead of an empty/escaped blob.
        serde_json::Value::String(s) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(parsed) => argument_text(&parsed),
            Err(_) => Text::raw(s.replace("\\n", "\n")),
        },
        serde_json::Value::Null => Text::default(),
        serde_json::Value::Object(map) if !map.is_empty() => Text::from(record_lines(map, 0)),
        // Scalars, arrays, and the empty object render as pretty JSON,
        // matching the frontend's top-level fallback.
        other => {
            Text::raw(serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()))
        }
    }
}

/// One `key:` row per entry, two columns of indent per nesting level
/// (the frontend's `pl-4`). Scalars ride on the key line; nested
/// records and multiline strings break to indented lines below.
fn record_lines(
    map: &serde_json::Map<String, serde_json::Value>,
    indent: usize,
) -> Vec<Line<'static>> {
    const KEY: Style = Style::new().add_modifier(Modifier::BOLD);
    let pad = "  ".repeat(indent);
    let mut out = Vec::new();

    for (key, value) in map {
        match value {
            serde_json::Value::Object(inner) => {
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}:"), KEY),
                ]));
                out.extend(record_lines(inner, indent + 1));
            }
            // A Line cannot hold '\n', so a multiline string splits:
            // head rides on the key row, body lines indent one level so
            // wrapped prose does not collide visually with sibling keys.
            serde_json::Value::String(s) if s.contains('\n') => {
                let mut parts = s.lines();
                out.push(Line::from(vec![
                    Span::raw(pad.clone()),
                    Span::styled(format!("{key}: "), KEY),
                    Span::raw(parts.next().unwrap_or_default().to_owned()),
                ]));
                let body_pad = "  ".repeat(indent + 1);
                out.extend(parts.map(|part| Line::from(format!("{body_pad}{part}"))));
            }
            scalar => out.push(Line::from(vec![
                Span::raw(pad.clone()),
                Span::styled(format!("{key}: "), KEY),
                scalar_span(scalar),
            ])),
        }
    }
    out
}

/// Scalar mapping of the frontend's `renderValue`: string -> raw,
/// number/bool -> String(v), null -> italic `null` (the `<em>`),
/// arrays and anything else -> compact JSON (the `.otherwise` arm).
fn scalar_span(value: &serde_json::Value) -> Span<'static> {
    match value {
        serde_json::Value::String(s) => Span::raw(s.clone()),
        serde_json::Value::Number(n) => Span::raw(n.to_string()),
        serde_json::Value::Bool(b) => Span::raw(b.to_string()),
        serde_json::Value::Null => {
            Span::styled("null", Style::new().add_modifier(Modifier::ITALIC))
        }
        other => Span::raw(serde_json::to_string(other).unwrap_or_else(|_| other.to_string())),
    }
}

fn render_input_lines(user_input: &str, width: usize) -> Vec<Line<'_>> {
    // Use split('\n') instead of Text::from (which calls str::lines()).
    // str::lines() drops a trailing newline, so the cursor would land on
    // the wrong line when user_input ends with '\n'.
    wrap_and_tint(
        Text::from(user_input.split('\n').map(Line::from).collect::<Vec<_>>()),
        width,
        Style::default(),
    )
}

fn build_input_field(input_lines: Vec<Line<'_>>, border_color: Color) -> impl Widget {
    Paragraph::new(Text::from(input_lines)).block(
        Block::new()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(border_color)),
    )
}

#[cfg(test)]
mod marker_tests {
    use super::*;

    #[test]
    fn failure_marker_becomes_a_tinted_span() {
        let source = format!("{FAILURE_MARKER}The round failed: boom");
        let text = render_user_text(&source);
        let first = text.lines.first().expect("marker text has a line");
        let prefix = &first.spans[0];
        assert_eq!(prefix.content, FAILURE_MARKER);
        assert_eq!(prefix.style.fg, Some(Color::Yellow));
    }

    #[test]
    fn plain_user_text_renders_without_marker() {
        let text = render_user_text("just asking");
        for line in text.lines {
            for span in line.spans {
                assert!(!span.content.contains(FAILURE_MARKER));
            }
        }
    }
}
