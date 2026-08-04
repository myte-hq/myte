use futures::stream::BoxStream;
use rig_core::agent::{MultiTurnStreamItem, PromptResponse, StreamingError};
use rig_core::providers::ollama;
use rig_core::streaming::{StreamedAssistantContent, ToolCallDeltaContent};

use crate::harness::{PromptOutput, PromptResult, extract_prompt_output};
use crate::tools::ToolContext;
use crate::transcript::History;

pub enum StreamEvent {
    TextDelta { text: String },
    ReasoningDelta { text: String },
    ToolCallBegin { name: String },
    ToolCallDelta { text: String },
    ToolCallEnd { name: String, args: String },

    End { result: PromptResult },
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
