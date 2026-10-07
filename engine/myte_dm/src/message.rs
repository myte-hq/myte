//! LLM message history types mirrored from `rig`
//!
//! ---
//! Mirror of `rig` message module types with minor tweaks and TS export.
//! Converting from `rig` messages is lossy. Only text content is kept - for simplicity, can be implemented later.

use std::collections::{HashMap, VecDeque};

use rig_core::agent::Text;
use rig_core::{OneOrMany, message as rig};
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

/// Loops through messages, tracking agent tool calls and generating new correlation
/// keys (internal_call_id) for each tool call - tool result pair.
/// Relies on the ordering of tool calls and tool matching 1:1.
pub fn stamp_correlation_keys(messages: &mut [Message]) {
    let mut open: HashMap<String, VecDeque<String>> = HashMap::new();
    for message in messages {
        match message {
            Message::Assistant { content, .. } => {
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
#[serde(tag = "type", rename_all = "camelCase")]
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
        /// Provider-assigned assistant message ID, when available.
        id: Option<String>,
        /// The assistant content items.
        content: Vec<AssistantContent>,
    },
}

/// Describes the content of a message sent by "the user" (= our application)
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UserContent {
    /// Plain text user content.
    Text {
        /// The text content.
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
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AssistantContent {
    /// Plain assistant text.
    Text {
        /// The text content.
        text: String,
    },
    /// Tool call requested by the assistant.
    #[serde(rename_all = "camelCase")]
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

/// A single block of structured reasoning content.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ReasoningContent {
    /// Plain reasoning text with an optional provider signature.
    Text {
        /// The reasoning text.
        text: String,
        /// Provider signature for the reasoning text, when supplied.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// Provider-encrypted reasoning payload.
    Encrypted {
        /// The opaque encrypted payload.
        data: String,
    },
    /// Redacted reasoning payload preserved as opaque data.
    Redacted {
        /// The opaque redacted payload.
        data: String,
    },
    /// Provider-generated reasoning summary text.
    Summary {
        /// The summary text.
        summary: String,
    },
}

/// Structured reasoning ("thinking") emitted by a model, as a list of content blocks.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct Reasoning {
    /// Provider reasoning identifier, when supplied by the upstream API.
    pub id: Option<String>,
    /// Ordered reasoning content blocks.
    pub content: Vec<ReasoningContent>,
}

/// Describes a tool call with an id and function to call, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// Provider-supplied tool call ID.
    /// This ID is not guaranteed to be unique per tool call.
    pub id: String,
    /// Provider-specific call ID used by some APIs for tool result correlation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// Engine-generated correlation key, guaranteed to be unique
    /// per tool call and may match one ToolResult.
    pub internal_call_id: String,
    /// Function name and JSON arguments requested by the model.
    pub function: ToolFunction,
    /// Optional cryptographic signature for the tool call.
    pub signature: Option<String>,
}

impl From<rig::ToolCall> for ToolCall {
    fn from(value: rig::ToolCall) -> Self {
        ToolCall {
            id: value.id,
            call_id: value.call_id,
            // NOTE: internal ID is empty until stamped,
            // see stamp_correlation_keys.
            internal_call_id: String::new(),
            function: ToolFunction {
                name: value.function.name,
                arguments: value.function.arguments,
            },
            signature: value.signature,
        }
    }
}

/// Describes a tool function to call with a name and arguments, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct ToolFunction {
    /// Tool/function name to invoke.
    pub name: String,
    /// JSON arguments for the tool/function.
    #[ts(type = "unknown")]
    pub arguments: serde_json::Value,
}

/// Tool result content containing information about a tool call and it's resulting content.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    /// Tool call ID that this result answers.
    pub id: String,
    /// Provider-specific call ID, when distinct from `id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// Engine-provided internal call id for correlation with tool calls.
    pub internal_call_id: String,
    /// Whether the tool call this result answers failed.
    /// Stamped by the engine from agent-loop outcome knowledge;
    /// plain tool outputs never mark this themselves.
    #[serde(default)]
    pub is_error: bool,
    /// One or more content items produced by the tool.
    pub content: Vec<ToolResultContent>,
}

/// Describes the content of a tool result.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToolResultContent {
    /// Plain text tool output.
    Text {
        /// The text content.
        text: String,
    },
}

impl Message {
    /// Whether this message converts into a `rig` message: `OneOrMany`
    /// requires at least one content item, so content-less messages must
    /// never reach the outbound history conversion.
    pub fn has_content(&self) -> bool {
        match self {
            Message::System { .. } => true,
            Message::User { content } => !content.is_empty(),
            Message::Assistant { content, .. } => !content.is_empty(),
        }
    }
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
            rig::Message::Assistant { id, content } => Message::Assistant {
                id,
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
        rig::UserContent::Text(text) => Some(UserContent::Text { text: text.text }),
        rig::UserContent::ToolResult(value) => Some(UserContent::ToolResult {
            result: ToolResult::from(value),
        }),
        rig::UserContent::Image(..) => None,
        rig::UserContent::Audio(..) => None,
        rig::UserContent::Video(..) => None,
        rig::UserContent::Document(..) => None,
    }
}

fn assistant_content_inbound(content: rig::AssistantContent) -> Option<AssistantContent> {
    match content {
        rig::AssistantContent::Text(text) => Some(AssistantContent::Text { text: text.text }),
        rig::AssistantContent::ToolCall(tool_call) => Some(AssistantContent::ToolCall {
            tool_call: ToolCall::from(tool_call),
        }),
        rig::AssistantContent::Reasoning(reasoning) => Some(AssistantContent::Reasoning {
            reasoning: Reasoning::from(reasoning),
        }),
        rig::AssistantContent::Image(..) => None,
    }
}

impl From<rig::Reasoning> for Reasoning {
    fn from(reasoning: rig::Reasoning) -> Self {
        Reasoning {
            id: reasoning.id,
            content: reasoning
                .content
                .into_iter()
                .flat_map(|content| match content {
                    rig::ReasoningContent::Text { text, signature } => {
                        Some(ReasoningContent::Text { text, signature })
                    }
                    rig::ReasoningContent::Summary(summary) => {
                        Some(ReasoningContent::Summary { summary })
                    }
                    rig::ReasoningContent::Encrypted(data) => {
                        Some(ReasoningContent::Encrypted { data })
                    }
                    rig::ReasoningContent::Redacted { data } => {
                        Some(ReasoningContent::Redacted { data })
                    }
                    _ => None,
                })
                .collect(),
        }
    }
}

impl From<rig::ToolResult> for ToolResult {
    fn from(value: rig::ToolResult) -> Self {
        ToolResult {
            id: value.id,
            call_id: value.call_id,
            // Stamped later by `stamp_correlation_keys`.
            internal_call_id: String::new(),
            // Stamped later by `ToolOutcomeLog`; assume success until then.
            is_error: false,
            content: value
                .content
                .into_iter()
                .flat_map(|content| match content {
                    rig::ToolResultContent::Text(text) => {
                        Some(ToolResultContent::Text { text: text.text })
                    }
                    rig::ToolResultContent::Image(..) => None,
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
                content: rig_core::OneOrMany::many(content.into_iter().map(user_content_outbound))
                    .expect("Missing user content"),
            },
            Message::Assistant { id, content } => rig::Message::Assistant {
                id,
                content: rig_core::OneOrMany::many(
                    content.into_iter().map(assistant_content_outbound),
                )
                .expect("Missing assistant content"),
            },
        }
    }
}

fn user_content_outbound(content: UserContent) -> rig::UserContent {
    match content {
        UserContent::Text { text } => rig::UserContent::Text(Text::new(text)),
        UserContent::ToolResult { result } => rig::UserContent::ToolResult(rig::ToolResult {
            id: result.id,
            call_id: result.call_id,
            content: OneOrMany::many(
                result
                    .content
                    .into_iter()
                    .map(|content| match content {
                        ToolResultContent::Text { text } => {
                            rig::ToolResultContent::Text(Text::new(text))
                        }
                    })
                    .collect::<Vec<_>>(),
            )
            .expect("Missing tool result content."),
        }),
    }
}

fn assistant_content_outbound(content: AssistantContent) -> rig::AssistantContent {
    match content {
        AssistantContent::Text { text } => rig::AssistantContent::Text(Text::new(text)),
        AssistantContent::Reasoning { reasoning } => rig::AssistantContent::Reasoning({
            let mut output = rig::Reasoning::new("");
            output.id = reasoning.id;
            output.content = reasoning
                .content
                .into_iter()
                .map(|content| match content {
                    ReasoningContent::Text { text, signature } => {
                        rig::ReasoningContent::Text { text, signature }
                    }
                    ReasoningContent::Summary { summary } => {
                        rig::ReasoningContent::Summary(summary)
                    }
                    ReasoningContent::Encrypted { data } => rig::ReasoningContent::Encrypted(data),
                    ReasoningContent::Redacted { data } => rig::ReasoningContent::Redacted { data },
                })
                .collect();
            output
        }),
        AssistantContent::ToolCall { tool_call } => {
            rig::AssistantContent::ToolCall(rig::ToolCall {
                id: tool_call.id,
                call_id: tool_call.call_id,
                function: rig::ToolFunction {
                    name: tool_call.function.name,
                    arguments: tool_call.function.arguments,
                },
                signature: tool_call.signature,
                additional_params: None,
            })
        }
    }
}

#[cfg(test)]
mod outbound_tests {
    use super::*;

    /// The shape a salvaged failed round used to commit: an empty assistant
    /// message between two user messages. `OneOrMany` rejects empty content,
    /// so the unfiltered history panics in the `rig` conversion. The filter
    /// at the `.history()` boundary must keep it out.
    #[test]
    fn poisoned_history_exports_without_panic() {
        let history = vec![
            Message::User {
                content: vec![UserContent::Text {
                    text: "d".to_string(),
                }],
            },
            Message::Assistant {
                id: None,
                content: vec![],
            },
            Message::User {
                content: vec![UserContent::Text {
                    text: "[!] The round failed".to_string(),
                }],
            },
        ];

        let exportable: Vec<Message> = history
            .iter()
            .filter(|message| message.has_content())
            .cloned()
            .collect();
        let rig_messages: Vec<rig::Message> = exportable
            .into_iter()
            .map(rig::Message::from)
            .collect();

        assert_eq!(rig_messages.len(), 2);
    }
}
