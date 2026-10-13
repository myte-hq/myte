//! Assertion helpers shared by the test modules of this crate.

use crate::message::{Message, ToolResult, ToolResultContent, UserContent};

/// The text of a tool result with one text item.
pub fn text_of(result: &ToolResult) -> &str {
    match &result.content[..] {
        [ToolResultContent::Text { text }] => text,
        other => panic!("expected one text item, got {other:?}"),
    }
}

/// The tool result in `messages` that answers `call_id`.
pub fn answer<'m>(messages: &'m [Message], call_id: &str) -> &'m ToolResult {
    messages
        .iter()
        .filter_map(|message| match message {
            Message::User { content } => Some(content),
            _ => None,
        })
        .flatten()
        .find_map(|content| match content {
            UserContent::ToolResult { result } if result.id == call_id => Some(result),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no answer to {call_id}: {messages:?}"))
}
