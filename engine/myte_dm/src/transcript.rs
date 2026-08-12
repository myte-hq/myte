use serde::{Deserialize, Serialize};
use ts_rs::TS;

mod rig_types {
    pub use rig_core::OneOrMany;
    pub use rig_core::message::{
        AssistantContent, Message, Reasoning, ReasoningContent, Text, ToolCall, ToolFunction,
        ToolResultContent, UserContent,
    };
}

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

impl From<Vec<rig_types::Message>> for Transcript {
    fn from(value: Vec<rig_types::Message>) -> Self {
        Transcript {
            messages: value.into_iter().map(Message::from).collect(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    System {
        content: String,
    },
    User {
        content: Vec<UserContent>,
    },
    Assistant {
        id: Option<String>,
        content: Vec<AssistantContent>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum UserContent {
    Text { text: String },
    ToolResult { result: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AssistantContent {
    Text { text: String },
    Reasoning { reasoning: Reasoning },
    ToolCall { tool_call: ToolCall },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct Reasoning {
    pub id: Option<String>,
    pub content: Vec<ReasoningContent>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ReasoningContent {
    Text { text: String },
    Summary { summary: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct ToolCall {
    pub id: String,
    pub call_id: Option<String>,
    pub function: ToolFunction,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
pub struct ToolFunction {
    pub name: String,
    #[ts(type = "unknown")]
    pub arguments: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolResultContent {
    Text { text: String },
}

impl From<rig_types::Message> for Message {
    fn from(value: rig_types::Message) -> Self {
        match value {
            rig_types::Message::System { content } => Message::System { content },
            rig_types::Message::User { content } => Message::User {
                content: content.into_iter().flat_map(user_content_inbound).collect(),
            },
            rig_types::Message::Assistant { id, content } => Message::Assistant {
                id,
                content: content
                    .into_iter()
                    .flat_map(assistant_content_inbound)
                    .collect(),
            },
        }
    }
}

fn user_content_inbound(content: rig_types::UserContent) -> Option<UserContent> {
    todo!()
}

fn assistant_content_inbound(content: rig_types::AssistantContent) -> Option<AssistantContent> {
    todo!()
}

impl From<Message> for rig_types::Message {
    fn from(value: Message) -> Self {
        match value {
            Message::System { content } => rig_types::Message::System { content },
            Message::User { content } => rig_types::Message::User {
                content: rig_types::OneOrMany::many(content.into_iter().map(user_content_outbound))
                    .expect("Missing user content"),
            },
            Message::Assistant { id, content } => rig_types::Message::Assistant {
                id,
                content: rig_types::OneOrMany::many(
                    content.into_iter().map(assistant_content_outbound),
                )
                .expect("Missing assistant content"),
            },
        }
    }
}

fn user_content_outbound(content: UserContent) -> rig_types::UserContent {
    todo!()
}

fn assistant_content_outbound(content: AssistantContent) -> rig_types::AssistantContent {
    todo!()
}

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
//                 rig_types::Message::System { content: _ } => {}
//                 rig_types::Message::User { content } => {
//                     if let rig_types::UserContent::Text(text) = content.first() {
//                         if let Some(exchange) = current.take() {
//                             transcript.push(exchange);
//                         }
//                         current = Some(Exchange::new(text.to_string()));
//                     }
//                 }
//                 rig_types::Message::Assistant { id: _, content } => {
//                     if let Some(current) = &mut current {
//                         for item in content.iter() {
//                             current.blocks.push(match item {
//                                 rig_types::AssistantContent::Text(text) => Block::Text {
//                                     text: text.to_string(),
//                                 },
//                                 rig_types::AssistantContent::Reasoning(reasoning) => {
//                                     Block::Reasoning {
//                                         reasoning: reasoning
//                                             .first_text()
//                                             .map(ToString::to_string)
//                                             .unwrap_or_default(),
//                                     }
//                                 }
//                                 rig_types::AssistantContent::ToolCall(tool_call) => {
//                                     Block::ToolCall {
//                                         name: tool_call.function.name.to_string(),
//                                         args: tool_call.function.arguments.to_string(),
//                                     }
//                                 }
//                                 rig_types::AssistantContent::Image(_image) => Block::Text {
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
