/// # Transcript module
///
/// Defines a `Transcript` container type that represents a full or partial LLM agent conversation.
/// Mostly a one-for-one copy rig's internal `Message` type but a bit simpler and with typescript exports.
/// Ignores LLM mutimedia support, only text content is kept atm.
use rig_core::agent::Text;
use rig_core::{OneOrMany, message};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Debug, Default, Deserialize, Serialize, TS)]
pub struct Transcript {
    pub messages: Vec<Message>,
}

impl Transcript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn extend(&mut self, other: Transcript) {
        self.messages.extend(other.messages)
    }
}

impl From<Vec<Message>> for Transcript {
    fn from(value: Vec<Message>) -> Self {
        Transcript { messages: value }
    }
}

impl From<Vec<message::Message>> for Transcript {
    fn from(value: Vec<message::Message>) -> Self {
        Transcript {
            messages: value.into_iter().map(Message::from).collect(),
        }
    }
}

// ------- TYPE DEFINITIONS -------
// Owned, TS-compatible mirror of Rig's provider-agonistic Message type.

/// A provider-agnostic chat message.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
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
#[serde(tag = "type", rename_all = "lowercase")]
pub enum UserContent {
    /// Plain text user content.
    Text { text: String },
    /// Result of a tool call returned as user-visible context to the model.
    ToolResult { result: ToolResult },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AssistantContent {
    /// Plain assistant text.
    Text { text: String },
    /// Tool call requested by the assistant.
    ToolCall { tool_call: ToolCall },
    /// Structured reasoning emitted by the assistant.
    Reasoning { reasoning: Reasoning },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ReasoningContent {
    /// Plain reasoning text with an optional provider signature.
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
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
pub struct ToolResult {
    /// Tool call ID that this result answers.
    pub id: String,
    /// Provider-specific call ID, when distinct from `id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    /// One or more content items produced by the tool.
    pub content: Vec<ToolResultContent>,
}

/// Describes the content of a tool result.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolResultContent {
    Text { text: String },
}

/// Describes a tool call with an id and function to call, generally produced by a provider.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct ToolCall {
    /// Provider-supplied tool call ID.
    pub id: String,
    /// Provider-specific call ID used by some APIs for tool result correlation.
    pub call_id: Option<String>,
    /// Function name and JSON arguments requested by the model.
    pub function: ToolFunction,
    /// Optional cryptographic signature for the tool call.
    pub signature: Option<String>,
}

impl From<message::ToolCall> for ToolCall {
    fn from(value: message::ToolCall) -> Self {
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

impl From<message::Message> for Message {
    fn from(value: message::Message) -> Self {
        match value {
            message::Message::System { content } => Message::System { content },
            message::Message::User { content } => Message::User {
                content: content.into_iter().flat_map(user_content_inbound).collect(),
            },
            message::Message::Assistant { id, content } => Message::Assistant {
                id,
                content: content
                    .into_iter()
                    .flat_map(assistant_content_inbound)
                    .collect(),
            },
        }
    }
}

fn user_content_inbound(content: message::UserContent) -> Option<UserContent> {
    match content {
        message::UserContent::Text(text) => Some(UserContent::Text { text: text.text }),
        message::UserContent::ToolResult(value) => Some(UserContent::ToolResult {
            result: ToolResult::from(value),
        }),
        message::UserContent::Image(..) => None,
        message::UserContent::Audio(..) => None,
        message::UserContent::Video(..) => None,
        message::UserContent::Document(..) => None,
    }
}

fn assistant_content_inbound(content: message::AssistantContent) -> Option<AssistantContent> {
    match content {
        message::AssistantContent::Text(text) => Some(AssistantContent::Text { text: text.text }),
        message::AssistantContent::ToolCall(tool_call) => Some(AssistantContent::ToolCall {
            tool_call: ToolCall::from(tool_call),
        }),
        message::AssistantContent::Reasoning(reasoning) => Some(AssistantContent::Reasoning {
            reasoning: Reasoning::from(reasoning),
        }),
        message::AssistantContent::Image(..) => None,
    }
}

impl From<message::Reasoning> for Reasoning {
    fn from(reasoning: message::Reasoning) -> Self {
        Reasoning {
            id: reasoning.id,
            content: reasoning
                .content
                .into_iter()
                .flat_map(|content| match content {
                    message::ReasoningContent::Text { text, signature } => {
                        Some(ReasoningContent::Text { text, signature })
                    }
                    message::ReasoningContent::Summary(summary) => {
                        Some(ReasoningContent::Summary { summary })
                    }
                    message::ReasoningContent::Encrypted(data) => {
                        Some(ReasoningContent::Encrypted { data })
                    }
                    message::ReasoningContent::Redacted { data } => {
                        Some(ReasoningContent::Redacted { data })
                    }
                    _ => None,
                })
                .collect(),
        }
    }
}

impl From<message::ToolResult> for ToolResult {
    fn from(value: message::ToolResult) -> Self {
        ToolResult {
            id: value.id,
            call_id: value.call_id,
            content: value
                .content
                .into_iter()
                .flat_map(|content| match content {
                    message::ToolResultContent::Text(text) => {
                        Some(ToolResultContent::Text { text: text.text })
                    }
                    message::ToolResultContent::Image(..) => None,
                })
                .collect(),
        }
    }
}

// ------- OUTBOUND: Myte to Rig --------

impl From<Message> for message::Message {
    fn from(value: Message) -> Self {
        match value {
            Message::System { content } => message::Message::System { content },
            Message::User { content } => message::Message::User {
                content: rig_core::OneOrMany::many(content.into_iter().map(user_content_outbound))
                    .expect("Missing user content"),
            },
            Message::Assistant { id, content } => message::Message::Assistant {
                id,
                content: rig_core::OneOrMany::many(
                    content.into_iter().map(assistant_content_outbound),
                )
                .expect("Missing assistant content"),
            },
        }
    }
}

fn user_content_outbound(content: UserContent) -> message::UserContent {
    match content {
        UserContent::Text { text } => message::UserContent::Text(Text::new(text)),
        UserContent::ToolResult { result } => {
            message::UserContent::ToolResult(message::ToolResult {
                id: result.id,
                call_id: result.call_id,
                content: OneOrMany::many(
                    result
                        .content
                        .into_iter()
                        .map(|content| match content {
                            ToolResultContent::Text { text } => {
                                message::ToolResultContent::Text(Text::new(text))
                            }
                        })
                        .collect::<Vec<_>>(),
                )
                .expect("Missing tool result content."),
            })
        }
    }
}

fn assistant_content_outbound(content: AssistantContent) -> message::AssistantContent {
    match content {
        AssistantContent::Text { text } => message::AssistantContent::Text(Text::new(text)),
        AssistantContent::Reasoning { reasoning } => message::AssistantContent::Reasoning({
            let mut output = message::Reasoning::new("");
            output.id = reasoning.id;
            output.content = reasoning
                .content
                .into_iter()
                .map(|content| match content {
                    ReasoningContent::Text { text, signature } => {
                        message::ReasoningContent::Text { text, signature }
                    }
                    ReasoningContent::Summary { summary } => {
                        message::ReasoningContent::Summary(summary)
                    }
                    ReasoningContent::Encrypted { data } => {
                        message::ReasoningContent::Encrypted(data)
                    }
                    ReasoningContent::Redacted { data } => {
                        message::ReasoningContent::Redacted { data }
                    }
                })
                .collect();
            output
        }),
        AssistantContent::ToolCall { tool_call } => {
            message::AssistantContent::ToolCall(message::ToolCall {
                id: tool_call.id,
                call_id: tool_call.call_id,
                function: message::ToolFunction {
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
//                 // Logged operations are not considered part of the exchange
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
//
// impl History {
//     pub fn new() -> Self {
//         History::default()
//     }
//
//     pub fn extend(&mut self, delta: History) {
//         self.messages.extend(delta.messages)
//     }
//
//     pub fn transcript(&self) -> Vec<Exchange> {
//         let mut transcript = Vec::new();
//
//         let mut current: Option<Exchange> = None;
//
//         for message in &self.messages {
//             match message {
//                 message::Message::System { content: _ } => {}
//                 message::Message::User { content } => {
//                     if let message::UserContent::Text(text) = content.first() {
//                         if let Some(exchange) = current.take() {
//                             transcript.push(exchange);
//                         }
//                         current = Some(Exchange::new(text.to_string()));
//                     }
//                 }
//                 message::Message::Assistant { id: _, content } => {
//                     if let Some(current) = &mut current {
//                         for item in content.iter() {
//                             current.blocks.push(match item {
//                                 message::AssistantContent::Text(text) => Block::Text {
//                                     text: text.to_string(),
//                                 },
//                                 message::AssistantContent::Reasoning(reasoning) => {
//                                     Block::Reasoning {
//                                         reasoning: reasoning
//                                             .first_text()
//                                             .map(ToString::to_string)
//                                             .unwrap_or_default(),
//                                     }
//                                 }
//                                 message::AssistantContent::ToolCall(tool_call) => {
//                                     Block::ToolCall {
//                                         name: tool_call.function.name.to_string(),
//                                         args: tool_call.function.arguments.to_string(),
//                                     }
//                                 }
//                                 message::AssistantContent::Image(_image) => Block::Text {
//                                     text: "<image>".to_string(),
//                                 },
//                             });
//                         }
//                     }
//                 }
//             }
//         }
//
//         if let Some(exchange) = current.take() {
//             transcript.push(exchange);
//         }
//
//         transcript
//     }
// }
