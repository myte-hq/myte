//! LLM message history types mirrored from `rig`
//!
//! ---
//! Mirror of `rig` message module types with minor tweaks and TS export.
//! Converting from `rig` messages is lossy. Only text content is kept - for simplicity, can be implemented later.

use rig_core::agent::Text;
use rig_core::{OneOrMany, message as rig};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub fn import_rig_messages(messages: Vec<rig::Message>) -> Vec<Message> {
    messages.into_iter().map(Message::from).collect()
}

pub fn export_rig_messages(messages: Vec<Message>) -> Vec<rig::Message> {
    messages.into_iter().map(rig::Message::from).collect()
}

// ------- TYPE DEFINITIONS -------
// Owned, TS-compatible mirror of Rig's provider-agonistic Message type.

/// A provider-agnostic chat message.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Message {
    /// System message containing instruction text.
    System { content: String },
    /// User message containing one or more content types defined by `UserContent`.
    User { content: Vec<UserContent> },
    /// Assistant message containing one or more content types defined by `AssistantContent`.
    Assistant {
        /// Provider-assigned assistant message ID, when available.
        id: Option<String>,
        content: Vec<AssistantContent>,
    },
}

/// Describes the content of a message sent by "the user" (= our application)
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UserContent {
    /// Plain text user content.
    Text { text: String },
    /// Result of a tool call returned as user-visible context to the model.
    ToolResult { result: ToolResult },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AssistantContent {
    /// Plain assistant text.
    Text { text: String },
    /// Tool call requested by the assistant.
    #[serde(rename_all = "camelCase")]
    ToolCall { tool_call: ToolCall },
    /// Structured reasoning emitted by the assistant.
    Reasoning { reasoning: Reasoning },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ReasoningContent {
    /// Plain reasoning text with an optional provider signature.
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        signature: Option<String>,
    },
    /// Provider-encrypted reasoning payload.
    Encrypted { data: String },
    /// Redacted reasoning payload preserved as opaque data.
    Redacted { data: String },
    /// Provider-generated reasoning summary text.
    Summary { summary: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct Reasoning {
    /// Provider reasoning identifier, when supplied by the upstream API.
    pub id: Option<String>,
    /// Ordered reasoning content blocks.
    pub content: Vec<ReasoningContent>,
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
    /// One or more content items produced by the tool.
    pub content: Vec<ToolResultContent>,
}

/// Describes the content of a tool result.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToolResultContent {
    Text { text: String },
}

/// Describes a tool call with an id and function to call, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// Provider-supplied tool call ID.
    pub id: String,
    /// Provider-specific call ID used by some APIs for tool result correlation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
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

// NOTE: Old fn's related to streaming and the legacy simpler transcript type; kept as reference for
// new implementations (delete later)

// impl Transcript {
//     pub fn append_from_stream(&mut self, event: &StreamEvent) {
//         todo!();
//         match event {
//             StreamEvent::TextDelta { text } => match self.blocks.last_mut() {
//                 Some(Block::Text { text: buffer }) => buffer.push_str(text),
//                 _ => self.blocks.push(Block::Text { text: text.clone() }),
//             },
//             StreamEvent::ReasoningDelta { text } => match self.blocks.last_mut() {
//                 Some(Block::Reasoning { reasoning: buffer }) => buffer.push_str(text),
//                 _ => self.blocks.push(Block::Reasoning {
//                     reasoning: text.clone(),
//                 }),
//             },
//             StreamEvent::ToolCallBegin { name } => {
//                 self.blocks.push(Block::ToolCall {
//                     name: name.clone(),
//                     args: String::new(),
//                 });
//             }
//             StreamEvent::ToolCallDelta { text } => {
//                 if let Some(Block::ToolCall { args, .. }) = self.blocks.last_mut() {
//                     args.push_str(text);
//                 }
//             }
//             StreamEvent::ToolCallEnd { name, args } => match self.blocks.last_mut() {
//                 // The final call from the provider is authoritative.
//                 Some(Block::ToolCall { args: buffer, .. }) => *buffer = args.clone(),
//                 // No ToolCallBegin was seen for this call.
//                 _ => self.blocks.push(Block::ToolCall {
//                     name: name.clone(),
//                     args: args.clone(),
//                 }),
//             },
//             StreamEvent::OpLog { .. } => {
//                 // Logged commands are not considered part of the exchange
//                 // as it's not present in rig's Vec<Message> and would be pruned
//                 // on stream end
//             }
//             StreamEvent::End { result } => match result {
//                 Ok(_) => {}
//                 Err(error) => self.blocks.push(Block::Error {
//                     error: error.to_string(),
//                 }),
//             },
//         }
//     }
// }
