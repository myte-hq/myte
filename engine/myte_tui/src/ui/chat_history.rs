use std::collections::HashMap;

use myte_dm::message::{
    AssistantContent, Message, ReasoningContent, ToolResult, ToolResultContent, UserContent,
};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use crate::pane::PaneState;
use crate::ui::markdown;
use crate::ui::wrap::{bordered_lines, box_lines, wrap_and_tint};

pub fn build_chat_history_pane<'a>(
    transcript: Vec<Line<'a>>,
    pane_state: &PaneState,
) -> impl Widget {
    Paragraph::new(Text::from(transcript)).scroll((pane_state.scroll.offset, 0))
}

pub fn render_transcript<'a>(
    messages: impl IntoIterator<Item = &'a Message>,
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
            index.insert(&tool_call.id, slot);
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
            if let Some(&slot) = index.get(result.id.as_str()) {
                calls[slot].result = Some(result);
            }
        }
    }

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
                    if let UserContent::ToolResult { result } = item {
                        if index.contains_key(result.id.as_str()) {
                            continue;
                        }
                    }
                    if !lines.is_empty() {
                        lines.push(Line::default());
                    }
                    match item {
                        UserContent::Text { text } => {
                            lines.extend(box_lines(
                                markdown::render(text),
                                width,
                                Style::default().bg(Color::Black),
                            ));
                        }
                        UserContent::ToolResult { result } => {
                            lines.extend(result_lines(result, width));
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
                                lines.push(Line::from("Thinking…").fg(Color::Gray).italic());
                            }
                        }
                        AssistantContent::ToolCall { tool_call } => {
                            let result = index
                                .get(tool_call.id.as_str())
                                .and_then(|&s| calls[s].result);

                            let label = if result.is_some() {
                                tool_call.function.name.clone()
                            } else {
                                format!("{} · running…", tool_call.function.name)
                            };

                            lines.extend(bordered_lines(
                                Text::from(format_tool_arguments(&tool_call.function.arguments)),
                                width,
                                Some(&label),
                                Style::default().fg(Color::Cyan),
                                Style::default(),
                            ));

                            // The result hugs its call: no blank line
                            // between the two frames.
                            if let Some(result) = result {
                                lines.extend(result_lines(result, width));
                            }
                        }
                    }
                }
            }
        };
    }
    lines
}

/// Bordered rendering of a tool result. Shared by the orphan result
/// block in the user-message flow and the result block rendered
/// directly under its tool call.
fn result_lines(result: &ToolResult, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for item in &result.content {
        match item {
            ToolResultContent::Text { text } => {
                lines.extend(bordered_lines(
                    markdown::render(text),
                    width,
                    Some("result"),
                    Style::default().fg(Color::DarkGray),
                    Style::default(),
                ));
            }
        }
    }
    lines
}

fn format_tool_arguments(args: &serde_json::Value) -> String {
    match args {
        // Streaming case: arguments is the raw partial buffer wrapped as a
        // JSON string. Try to parse it as real JSON; if it parses, pretty-
        // print. If not (partial), show the raw text so the user sees live
        // progress instead of an empty/escaped blob.
        serde_json::Value::String(s) => match serde_json::from_str::<serde_json::Value>(s) {
            Ok(parsed) => format_tool_arguments(&parsed),
            Err(_) => s.replace("\\n", "\n"),
        },
        serde_json::Value::Null => String::new(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}
