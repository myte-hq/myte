//! LLM message history types mirrored from `rig`
//!
//! ---
//! Mirror of `rig` message module types with minor tweaks and TS export.
//! Converting from `rig` messages is lossy. Only text content is kept - for simplicity, can be implemented later.

use std::collections::{HashMap, VecDeque};

use rig::message as rig;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Convert `rig` history messages into myte [`Message`]s.
/// Lossy: non-text content such as images, audio and documents is dropped.
pub fn import_rig_messages(messages: Vec<rig::Message>) -> Vec<Message> {
    let mut messages = messages.into_iter().map(Message::from).collect::<Vec<_>>();
    stamp_correlation_keys(&mut messages);
    messages
}

/// Convert myte [`Message`]s back into `rig` messages,
/// ready to feed into a follow-up prompt.
pub fn export_rig_messages(messages: Vec<Message>) -> Vec<rig::Message> {
    messages.into_iter().map(rig::Message::from).collect()
}

/// Stamp matching `internal_call_id`s onto all [`ToolCall`] and [`ToolResult`] in the message list.
/// Rig's built in IDs are *not* unique for parallel tool calls and their results; this is a workaround.
/// The use case is to display results next to their origin tool calls in frontend.
/// Relies on the relative ordering of tool calls and tool results matching 1:1.
pub fn stamp_correlation_keys(messages: &mut [Message]) {
    let mut open: HashMap<String, VecDeque<String>> = HashMap::new();
    for message in messages {
        match message {
            Message::Assistant { content } => {
                open.clear();
                for item in content.iter_mut() {
                    if let AssistantContent::ToolCall { tool_call } = item {
                        let key = nanoid::nanoid!();

                        open.entry(tool_call.id.clone())
                            .or_default()
                            .push_back(key.clone());
                        tool_call.internal_call_id = key;
                    }
                }
            }
            Message::User { content } => {
                for item in content.iter_mut() {
                    if let UserContent::ToolResult { result } = item {
                        let key = open
                            .get_mut(&result.id)
                            .and_then(VecDeque::pop_front)
                            // Result with no matching tool call; mint a new key.
                            .unwrap_or_else(|| nanoid::nanoid!());
                        result.internal_call_id = key;
                    }
                }
            }
            Message::System { .. } => {}
        }
    }
}

// ------- TYPE DEFINITIONS -------

// Owned, TS-compatible mirror of Rig's provider-agonistic Message type.

/// A provider-agnostic chat message.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// System message containing instruction text.
    System {
        /// The instruction text.
        content: String,
    },
    /// User message containing one or more content types defined by `UserContent`.
    User {
        /// The user content items.
        content: Vec<UserContent>,
    },
    /// Assistant message containing one or more content types defined by `AssistantContent`.
    Assistant {
        /// The assistant content items.
        content: Vec<AssistantContent>,
    },
}

/// Describes the content of a message sent by "the user" (= our application)
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UserContent {
    /// Plain text user content.
    Text {
        /// The text content.
        text: String,
    },
    /// A note from the engine to the model, for example about an interrupt or a failure.
    /// The model reads it as a fenced code block with the `engine` label, see [`note_block`].
    /// Clients show it apart from the text of the user.
    Note {
        /// The text of the note.
        text: String,
    },
    /// Result of a tool call returned as user-visible context to the model.
    ToolResult {
        /// The tool result.
        result: ToolResult,
    },
}

/// Describes the content of a message sent by the assistant (= the model).
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AssistantContent {
    /// Plain assistant text.
    Text {
        /// The text content.
        text: String,
    },
    /// Tool call requested by the assistant.
    ToolCall {
        /// The requested tool call.
        tool_call: ToolCall,
    },
    /// Structured reasoning emitted by the assistant.
    Reasoning {
        /// The reasoning content.
        reasoning: Reasoning,
    },
}

/// Structured reasoning ("thinking") emitted by a model, as a single text block.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct Reasoning {
    /// Harness-generated block correlation key. Groups streaming reasoning
    /// deltas into blocks; not provider-supplied.
    pub id: Option<String>,
    /// The reasoning text, summaries included.
    pub text: String,
    /// Whether the provider withheld the reasoning text.
    #[serde(default, skip_serializing_if = "is_false")]
    pub redacted: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Describes a tool call with an id and function to call, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolCall {
    /// The call's one identity: the provider's id, or one `rig` issued
    /// when the provider sent none. Not guaranteed to be unique per tool call.
    pub id: String,
    /// Harness-generated correlation key, guaranteed to be unique
    /// per tool call and may match one ToolResult.
    pub internal_call_id: String,
    /// Function name and JSON arguments requested by the model.
    pub function: ToolFunction,
}

/// Describes a tool function to call with a name and arguments, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolFunction {
    /// Tool/function name to invoke.
    pub name: String,
    /// JSON arguments for the tool/function.
    #[ts(type = "unknown")]
    pub arguments: serde_json::Value,
}

/// Tool result content containing information about a tool call and it's resulting content.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolResult {
    /// ID of the tool call this result answers.
    pub id: String,
    /// Name of the executed tool, required by providers to replay the result.
    pub name: String,
    /// Harness-provided internal call id for correlation with tool calls.
    pub internal_call_id: String,
    /// Whether the tool call this result answers failed, was refused,
    /// or never ran.
    #[serde(default)]
    pub is_error: bool,
    /// One or more content items produced by the tool.
    pub content: Vec<ToolResultContent>,
}

/// Describes the content of a tool result.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolResultContent {
    /// Plain text tool output.
    Text {
        /// The text content.
        text: String,
    },
}

impl Message {
    /// A user message with one text item.
    pub fn user_text(text: &str) -> Self {
        Message::User {
            content: vec![UserContent::Text {
                text: text.to_string(),
            }],
        }
    }

    /// Whether this message converts into a `rig` message:
    /// content-less messages must never reach the outbound history conversion.
    pub fn has_content(&self) -> bool {
        match self {
            Message::System { .. } => true,
            Message::User { content } => !content.is_empty(),
            Message::Assistant { content } => !content.is_empty(),
        }
    }
}

/// The text that the model reads for a [`UserContent::Note`]: a code block with the `engine`
/// label. The fence is longer than any run of backticks in the note, so the note cannot
/// close its own block.
pub fn note_block(note: &str) -> String {
    let longest = note.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}engine\n{note}\n{fence}")
}

/// The note of a text that [`note_block`] made.
fn parse_note_block(text: &str) -> Option<&str> {
    let fence_len = text.find(|c| c != '`')?;
    let (fence, rest) = text.split_at(fence_len);
    let body = rest.strip_prefix("engine\n")?;
    let note = body.strip_suffix(fence)?.strip_suffix('\n')?;
    (fence_len >= 3).then_some(note)
}

// ------- INBOUND: Rig to Myte --------

// Conversion to our message format is lossy; we drop content we don't care about to keep the model
// as simple as possible. Our model must still contain all data nessecary to feed the message back
// into rig for a follow-up prompt.

impl From<rig::Message> for Message {
    fn from(value: rig::Message) -> Self {
        match value {
            rig::Message::System { content } => Message::System { content },
            rig::Message::User { content } => Message::User {
                content: content.into_iter().flat_map(user_content_inbound).collect(),
            },
            rig::Message::Assistant(rig::AssistantMessage { content, .. }) => Message::Assistant {
                content: content
                    .into_iter()
                    .flat_map(assistant_content_inbound)
                    .collect(),
            },
        }
    }
}

fn user_content_inbound(content: rig::UserContent) -> Option<UserContent> {
    match content {
        rig::UserContent::Text(text) => Some(match parse_note_block(&text.text) {
            Some(note) => UserContent::Note {
                text: note.to_string(),
            },
            None => UserContent::Text { text: text.text },
        }),
        rig::UserContent::ToolResult(result) => Some(UserContent::ToolResult {
            result: ToolResult::from(result),
        }),
        rig::UserContent::Image(..)
        | rig::UserContent::Audio(..)
        | rig::UserContent::Video(..)
        | rig::UserContent::Document(..) => None,
    }
}

fn assistant_content_inbound(content: rig::AssistantContent) -> Option<AssistantContent> {
    match content {
        rig::AssistantContent::Text(text) => Some(AssistantContent::Text { text: text.text }),
        rig::AssistantContent::ToolCall(tool_call) => Some(AssistantContent::ToolCall {
            tool_call: ToolCall::from(tool_call),
        }),
        rig::AssistantContent::Reasoning(reasoning) => Some(AssistantContent::Reasoning {
            reasoning: Reasoning {
                id: None,
                text: reasoning.text,
                redacted: reasoning.redacted,
            },
        }),
        // Images and provider-only items are not mirrored.
        _ => None,
    }
}

impl From<rig::ToolCall> for ToolCall {
    fn from(value: rig::ToolCall) -> Self {
        ToolCall {
            id: value.id.to_string(),
            // NOTE: internal ID is empty until stamped,
            // see stamp_correlation_keys.
            internal_call_id: String::new(),
            function: ToolFunction {
                name: value.function.name.to_string(),
                arguments: serde_json::Value::Object(value.function.arguments),
            },
        }
    }
}

impl From<rig::ToolResult> for ToolResult {
    fn from(value: rig::ToolResult) -> Self {
        ToolResult {
            id: value.call.to_string(),
            name: value.name.to_string(),
            // Stamped later by `stamp_correlation_keys`.
            internal_call_id: String::new(),
            is_error: value.is_error,
            content: value
                .content
                .into_iter()
                .flat_map(|content| match content {
                    rig::ToolResultContent::Text(text) => {
                        Some(ToolResultContent::Text { text: text.text })
                    }
                    rig::ToolResultContent::Image(..) | rig::ToolResultContent::Json { .. } => None,
                })
                .collect(),
        }
    }
}

// ------- OUTBOUND: Myte to Rig --------

impl From<Message> for rig::Message {
    fn from(value: Message) -> Self {
        match value {
            Message::System { content } => rig::Message::System { content },
            Message::User { content } => rig::Message::User {
                content: content.into_iter().map(user_content_outbound).collect(),
            },
            Message::Assistant { content } => rig::Message::Assistant(rig::AssistantMessage::new(
                content
                    .into_iter()
                    .map(assistant_content_outbound)
                    .collect(),
            )),
        }
    }
}

fn user_content_outbound(content: UserContent) -> rig::UserContent {
    match content {
        UserContent::Text { text } => rig::UserContent::Text(rig::Text::new(text)),
        UserContent::Note { text } => rig::UserContent::Text(rig::Text::new(note_block(&text))),
        UserContent::ToolResult { result } => rig::UserContent::ToolResult(rig::ToolResult {
            call: rig::CallId::from_wire(result.id),
            name: tool_name(result.name),
            content: result
                .content
                .into_iter()
                .map(|content| match content {
                    ToolResultContent::Text { text } => {
                        rig::ToolResultContent::Text(rig::Text::new(text))
                    }
                })
                .collect(),
            is_error: result.is_error,
        }),
    }
}

fn assistant_content_outbound(content: AssistantContent) -> rig::AssistantContent {
    match content {
        AssistantContent::Text { text } => rig::AssistantContent::Text(rig::Text::new(text)),
        AssistantContent::Reasoning { reasoning } => {
            rig::AssistantContent::Reasoning(rig::Reasoning {
                text: reasoning.text,
                redacted: reasoning.redacted,
                native: None,
            })
        }
        AssistantContent::ToolCall { tool_call } => {
            rig::AssistantContent::ToolCall(rig::ToolCall::new(
                rig::CallId::from_wire(tool_call.id),
                rig::ToolFunction::new(
                    tool_name(tool_call.function.name),
                    tool_call.function.arguments,
                ),
            ))
        }
    }
}

/// A tool name as `rig` requires it: never empty, so a corrupted mirror
/// falls back to a placeholder instead of failing the history export.
fn tool_name(name: String) -> rig::ToolName {
    rig::ToolName::new(name).unwrap_or_else(|_| {
        rig::ToolName::new("unknown").expect("ToolName::new must accept the non-empty fallback")
    })
}

#[cfg(test)]
mod outbound_tests {
    use super::*;

    #[test]
    fn tool_result_round_trip() {
        let rig_result = rig::ToolResult {
            call: rig::CallId::from_wire("call_1"),
            name: rig::ToolName::new("set_campaign_title").unwrap(),
            content: vec![rig::ToolResultContent::Text(rig::Text::new("done"))],
            is_error: false,
        };

        let myte = ToolResult::from(rig_result.clone());
        assert_eq!(myte.id, "call_1");
        assert_eq!(myte.name, "set_campaign_title");

        let outbound = user_content_outbound(UserContent::ToolResult { result: myte });
        let rig::UserContent::ToolResult(result) = outbound else {
            panic!("expected a tool result");
        };
        assert_eq!(result.call, rig_result.call);
        assert_eq!(result.name, rig_result.name);
        assert_eq!(result.content, rig_result.content);
    }

    fn round_trip(content: UserContent) -> UserContent {
        user_content_inbound(user_content_outbound(content)).unwrap()
    }

    #[test]
    fn a_note_reaches_the_model_as_an_engine_block() {
        let rig::UserContent::Text(text) = user_content_outbound(UserContent::Note {
            text: "The user interrupted the round.".to_string(),
        }) else {
            panic!("expected text");
        };
        assert_eq!(text.text, "```engine\nThe user interrupted the round.\n```");
    }

    #[test]
    fn a_note_survives_the_round_trip() {
        for note in ["plain", "with ``` a fence", "````", "two\nlines", ""] {
            let content = round_trip(UserContent::Note {
                text: note.to_string(),
            });
            assert!(
                matches!(&content, UserContent::Note { text } if text == note),
                "{content:?}"
            );
        }
    }

    #[test]
    fn a_note_cannot_close_its_own_block() {
        assert_eq!(note_block("a ```` b"), "`````engine\na ```` b\n`````");
    }

    #[test]
    fn plain_text_stays_text() {
        for text in [
            "hi",
            "```rust\nfn x() {}\n```",
            "```engine",
            "``engine\nx\n``",
        ] {
            let content = round_trip(UserContent::Text {
                text: text.to_string(),
            });
            assert!(
                matches!(&content, UserContent::Text { text: t } if t == text),
                "{content:?}"
            );
        }
    }
}
