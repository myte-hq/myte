use rig_core::message::{AssistantContent, UserContent};
use rig_core::prelude::Message;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::event_stream::StreamEvent;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
pub enum Block {
    Text { text: String },
    Reasoning { reasoning: String },
    ToolCall { name: String, args: String },
    Error { error: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Exchange {
    pub prompt: String,
    pub blocks: Vec<Block>,
}

impl Exchange {
    pub fn new(prompt: String) -> Self {
        Self {
            prompt,
            blocks: Vec::new(),
        }
    }

    pub fn append_from_stream(&mut self, event: &StreamEvent) {
        match event {
            StreamEvent::TextDelta { text } => match self.blocks.last_mut() {
                Some(Block::Text { text: buffer }) => buffer.push_str(text),
                _ => self.blocks.push(Block::Text { text: text.clone() }),
            },
            StreamEvent::ReasoningDelta { text } => match self.blocks.last_mut() {
                Some(Block::Reasoning { reasoning: buffer }) => buffer.push_str(text),
                _ => self.blocks.push(Block::Reasoning {
                    reasoning: text.clone(),
                }),
            },
            StreamEvent::ToolCallBegin { name } => {
                self.blocks.push(Block::ToolCall {
                    name: name.clone(),
                    args: String::new(),
                });
            }
            StreamEvent::ToolCallDelta { text } => {
                if let Some(Block::ToolCall { args, .. }) = self.blocks.last_mut() {
                    args.push_str(text);
                }
            }
            StreamEvent::ToolCallEnd { name, args } => match self.blocks.last_mut() {
                // The final call from the provider is authoritative.
                Some(Block::ToolCall { args: buffer, .. }) => *buffer = args.clone(),
                // No ToolCallBegin was seen for this call.
                _ => self.blocks.push(Block::ToolCall {
                    name: name.clone(),
                    args: args.clone(),
                }),
            },
            StreamEvent::OpLog { .. } => {
                // Logged operations are not considered part of the exchange
                // as it's not present in rig's Vec<Message> and would be pruned
                // on stream end
            }
            StreamEvent::End { result } => match result {
                Ok(_) => {}
                Err(error) => self.blocks.push(Block::Error {
                    error: error.to_string(),
                }),
            },
        }
    }
}

/// Opaque LLM chat history object.
/// Internally it's a `Vec<Message>` using rig's message type and serde impl.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct History {
    pub(crate) messages: Vec<Message>,
}

impl History {
    pub fn new() -> Self {
        History::default()
    }

    pub fn extend(&mut self, delta: History) {
        self.messages.extend(delta.messages)
    }

    pub fn transcript(&self) -> Vec<Exchange> {
        let mut transcript = Vec::new();

        let mut current: Option<Exchange> = None;

        for message in &self.messages {
            match message {
                Message::System { content: _ } => {}
                Message::User { content } => {
                    if let UserContent::Text(text) = content.first() {
                        if let Some(exchange) = current.take() {
                            transcript.push(exchange);
                        }
                        current = Some(Exchange::new(text.to_string()));
                    }
                }
                Message::Assistant { id: _, content } => {
                    if let Some(current) = &mut current {
                        for item in content.iter() {
                            current.blocks.push(match item {
                                AssistantContent::Text(text) => Block::Text {
                                    text: text.to_string(),
                                },
                                AssistantContent::Reasoning(reasoning) => Block::Reasoning {
                                    reasoning: reasoning
                                        .first_text()
                                        .map(ToString::to_string)
                                        .unwrap_or_default(),
                                },
                                AssistantContent::ToolCall(tool_call) => Block::ToolCall {
                                    name: tool_call.function.name.to_string(),
                                    args: tool_call.function.arguments.to_string(),
                                },
                                AssistantContent::Image(_image) => Block::Text {
                                    text: "<image>".to_string(),
                                },
                            });
                        }
                    }
                }
            }
        }

        if let Some(exchange) = current.take() {
            transcript.push(exchange);
        }

        transcript
    }
}

impl From<Vec<Message>> for History {
    fn from(value: Vec<Message>) -> Self {
        History { messages: value }
    }
}
