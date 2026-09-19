use myte_dm::message::{
    AssistantContent, Message, ReasoningContent, ToolResultContent, UserContent,
};
use ratatui::prelude::*;
use ratatui::widgets::Paragraph;

use crate::render::layout::PaneLayout;
use crate::render::wrap::{box_lines, wrap_and_tint};
use crate::state::AppState;

pub fn build_chat_history_pane(state: &mut AppState, layout: &PaneLayout) -> impl Widget {
    let chat_history_inner = layout.chat_history.inner(Margin::new(1, 0));
    let content_width = chat_history_inner.width as usize;
    let content_height = chat_history_inner.height;

    let mut all_lines: Vec<Line> = Vec::new();

    let stable_msgs = state
        .session
        .active_chat_history(state.selected_worker.clone());
    all_lines.extend(render_transcript(
        content_width,
        stable_msgs,
        state.show_reasoning,
    ));

    let streaming_msgs = state
        .streaming
        .messages
        .get(&state.selected_worker)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    // render_transcript only separates items within one call - its blank-line
    // check sees a fresh vec each time. Insert the separator at the batch
    // seam so a streaming user message does not touch the last stable line.
    let streaming_lines = render_transcript(content_width, streaming_msgs, state.show_reasoning);
    if !all_lines.is_empty() && !streaming_lines.is_empty() {
        all_lines.push(Line::default());
    }
    all_lines.extend(streaming_lines);

    // NOTE: Status at bottom of chat is turned off, not good UX, duplicates "Thinking..." text when show_reasoning == false

    // let current_status = match &state.selected_worker {
    //     None => &state.streaming.status,
    //     Some(id) => state
    //         .streaming
    //         .worker_status
    //         .get(id)
    //         .unwrap_or(&state.streaming.status),
    // };

    // if let Some(msg) = current_status.displayed_message() {
    //     all_lines.push(Line::default());
    //     all_lines.push(msg);
    // }

    if all_lines.is_empty() {
        all_lines.push(Line::from("Loaded templates:").bold());
        all_lines.extend(state.engine.list_loaded_templates().map(Line::from))
    }

    let combined = Text::from(all_lines);
    let total_height = combined.lines.len() as u16;

    // Side effect: Readjust scroll using calculated heights
    state.scroll.readjust(content_height, total_height);

    Paragraph::new(combined).scroll((state.scroll.offset, 0))
}

pub fn render_transcript<'a>(
    width: usize,
    messages: &'a [Message],
    show_reasoning: bool,
) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    for message in messages.iter() {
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
                                            Style::default().fg(Color::Green).bg(Color::Black),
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
                            if show_reasoning {
                                for item in &reasoning.content {
                                    match item {
                                        ReasoningContent::Text { text, .. } => {
                                            lines.extend(wrap_and_tint(
                                                tui_markdown::from_str(text),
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
                                lines.push(Line::from("Thinking...").fg(Color::Gray).italic());
                            }
                        }
                        AssistantContent::ToolCall { tool_call } => {
                            lines.extend(box_lines(
                                Text::from(format!(
                                    "{}:\n{}",
                                    tool_call.function.name,
                                    format_tool_arguments(&tool_call.function.arguments)
                                )),
                                width,
                                Style::default().fg(Color::Blue).bg(Color::Black),
                            ));
                        }
                    }
                }
            }
        };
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
