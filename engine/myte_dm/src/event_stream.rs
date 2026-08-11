use futures::stream::BoxStream;
use rig_core::agent::{MultiTurnStreamItem, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::harness::{OpLogEntry, PromptOutput, PromptResult, extract_prompt_output};
use crate::tools::ToolContext;

pub enum StreamEvent {
    TextDelta { text: String },
    ReasoningDelta { text: String },
    ToolCallBegin { name: String },
    ToolCallDelta { text: String },
    ToolCallEnd { name: String, args: String },
    OpLog { entry: OpLogEntry },
    End { result: PromptResult },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum StreamEventDto {
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ToolCallBegin {
        name: String,
    },
    ToolCallDelta {
        text: String,
    },
    ToolCallEnd {
        name: String,
        args: String,
    },
    OpLog {
        name: String,
        summary: String,
        success: bool,
        outcome: String,
    },
    EndError {
        error: String,
    },
    EndSuccess {
        output: PromptOutputDto,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PromptOutputDto {
    pub new_messages: String,
    pub campaign: Option<String>,
    pub action: Option<String>,
}

impl From<PromptOutput> for PromptOutputDto {
    fn from(
        PromptOutput {
            new_messages,
            campaign,
            action,
        }: PromptOutput,
    ) -> Self {
        PromptOutputDto {
            new_messages: serde_json::to_string(&new_messages)
                .expect("Unexpected serializer failure"),
            campaign: campaign
                .iter()
                .map(|campaign| {
                    serde_json::to_string(campaign).expect("Unexpected serializer failure")
                })
                .next(),
            action: action
                .iter()
                .map(|action| serde_json::to_string(action).expect("Unexpected serializer failure"))
                .next(),
        }
    }
}

impl From<StreamEvent> for StreamEventDto {
    fn from(value: StreamEvent) -> Self {
        match value {
            StreamEvent::TextDelta { text } => StreamEventDto::TextDelta { text },
            StreamEvent::ReasoningDelta { text } => StreamEventDto::ReasoningDelta { text },
            StreamEvent::ToolCallBegin { name } => StreamEventDto::ToolCallBegin { name },
            StreamEvent::ToolCallDelta { text } => StreamEventDto::ToolCallDelta { text },
            StreamEvent::ToolCallEnd { name, args } => StreamEventDto::ToolCallEnd { name, args },
            StreamEvent::OpLog { entry } => StreamEventDto::OpLog {
                name: entry.name.to_string(),
                summary: entry.summary,
                success: entry.outcome.is_ok(),
                outcome: match entry.outcome {
                    Ok(success) => success.message,
                    Err(error) => error.to_string(),
                },
            },
            StreamEvent::End { result } => match result {
                Ok(output) => StreamEventDto::EndSuccess {
                    output: PromptOutputDto::from(output),
                },
                Err(error) => StreamEventDto::EndError {
                    error: error.to_string(),
                },
            },
        }
    }
}

pub type EventStream = BoxStream<'static, StreamEvent>;

pub fn map_to_event<R>(
    stream_item: Result<MultiTurnStreamItem<R>, StreamingError>,
    tool_context: &ToolContext,
) -> Option<StreamEvent> {
    match stream_item {
        Ok(stream_item) => match stream_item {
            // LLM items
            MultiTurnStreamItem::StreamAssistantItem(item) => match item {
                StreamedAssistantContent::Text(text) => Some(StreamEvent::TextDelta {
                    text: text.to_string(),
                }),
                StreamedAssistantContent::ReasoningDelta { reasoning, .. } => {
                    Some(StreamEvent::ReasoningDelta { text: reasoning })
                }
                StreamedAssistantContent::ToolCallDelta { content, .. } => match content {
                    ToolCallDeltaContent::Name(name) => Some(StreamEvent::ToolCallBegin { name }),
                    ToolCallDeltaContent::Delta(text) => Some(StreamEvent::ToolCallDelta { text }),
                },
                StreamedAssistantContent::ToolCall { tool_call, .. } => {
                    let function = &tool_call.function;
                    Some(StreamEvent::ToolCallEnd {
                        name: function.name.clone(),
                        args: function.arguments.to_string(),
                    })
                }
                // StreamedAssistantContent::Reasoning(reasoning) => todo!(),
                // StreamedAssistantContent::Final(_) => todo!(),
                // StreamedAssistantContent::Unknown(value) => todo!(),
                _ => None,
            },
            // For e.g. ticking usage each call instead of at the end..
            MultiTurnStreamItem::CompletionCall(call) => None,

            // Tool exec handling (tools return "user items")
            MultiTurnStreamItem::ToolExecutionStart { .. } => None,
            MultiTurnStreamItem::StreamUserItem(item) => None,

            MultiTurnStreamItem::FinalResponse(fin) => Some(StreamEvent::End {
                result: Ok(extract_prompt_output(fin, tool_context)),
            }),
            _ => None,
        },
        Err(error) => Some(StreamEvent::End {
            result: Err(error.into()),
        }),
    }
}
