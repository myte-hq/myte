use std::borrow::Cow;

use futures::stream::BoxStream;
use myte_core::campaign::Campaign;
use rig_core::agent::{MultiTurnStreamItem, PromptResponse, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::persona::{Persona, masters};
use crate::tools::ToolContext;
use crate::transcript::Transcript;

/// Config object for a single prompt that either
/// borrows or owns its contents
pub struct Prompt<'a> {
    mode: PromptMode,
    input: Cow<'a, str>,
    history: Cow<'a, Transcript>,
    campaign: Cow<'a, Campaign>,
}

impl<'a> Prompt<'a> {
    pub fn new_owned(
        mode: PromptMode,
        input: String,
        history: Transcript,
        campaign: Campaign,
    ) -> Self {
        Self {
            mode,
            input: input.into(),
            history: Cow::Owned(history),
            campaign: Cow::Owned(campaign),
        }
    }

    pub fn new_borrowed(
        mode: PromptMode,
        input: &'a str,
        history: &'a Transcript,
        campaign: &'a Campaign,
    ) -> Self {
        Self {
            mode,
            input: input.into(),
            history: Cow::Borrowed(history),
            campaign: Cow::Borrowed(campaign),
        }
    }

    pub fn mode(&self) -> PromptMode {
        self.mode
    }

    pub fn input(&self) -> &str {
        self.input.as_ref()
    }

    pub fn history(&self) -> &Transcript {
        self.history.as_ref()
    }

    pub fn campaign(&self) -> &Campaign {
        self.campaign.as_ref()
    }
}

/// Used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run.
#[derive(Clone, Copy, Serialize, Deserialize, TS)]
pub enum PromptMode {
    /// Use the loremaster assistant to edit campaign; does not advance the story
    /// (no gameplay driving tools; worldbuilding assistant framework)
    Lore,

    /// Open table discussion with the main intent of committing a player action for the current turn
    /// (read-only tools + commit action; judge and helper (what *can* you do?))
    Action,

    /// Assumes the input to be a valid player action for a designated character; resolves a player turn with the dungeon master
    /// (full DM toolkit; allowed to edit campaign and story; extensive game engine knowledge)
    Dungeon,
}

impl PromptMode {
    pub fn persona(&self) -> Persona {
        match self {
            PromptMode::Lore => masters::lore_assistant(),
            PromptMode::Action => masters::action_assistant(),
            PromptMode::Dungeon => masters::dungeon_master(),
        }
    }
}

pub type PromptStream = BoxStream<'static, PromptEvent>;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub enum PromptEvent {
    TextDelta { text: String },
    ReasoningDelta { text: String },
    ToolCallBegin { name: String },
    ToolCallDelta { text: String },
    ToolCallEnd { name: String, args: String },
    Operation { report: OperationReport },
    End { result: PromptResult },
}

pub type PromptResult = std::result::Result<PromptOutput, String>;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PromptOutput {
    pub new_messages: Transcript,
    pub campaign: Option<Box<Campaign>>,
    pub action: Option<CharacterAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct OperationReport {
    pub name: String,
    pub summary: String,
    pub success: bool,
    pub outcome: String,
}

pub fn map_to_event<R>(
    stream_item: Result<MultiTurnStreamItem<R>, StreamingError>,
    tool_context: &ToolContext,
) -> Option<PromptEvent> {
    match stream_item {
        Ok(stream_item) => match stream_item {
            // LLM items
            MultiTurnStreamItem::StreamAssistantItem(item) => match item {
                StreamedAssistantContent::Text(text) => Some(PromptEvent::TextDelta {
                    text: text.to_string(),
                }),
                StreamedAssistantContent::ReasoningDelta { reasoning, .. } => {
                    Some(PromptEvent::ReasoningDelta { text: reasoning })
                }
                StreamedAssistantContent::ToolCallDelta { content, .. } => match content {
                    ToolCallDeltaContent::Name(name) => Some(PromptEvent::ToolCallBegin { name }),
                    ToolCallDeltaContent::Delta(text) => Some(PromptEvent::ToolCallDelta { text }),
                },
                StreamedAssistantContent::ToolCall { tool_call, .. } => {
                    let function = &tool_call.function;
                    Some(PromptEvent::ToolCallEnd {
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

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::End {
                result: Ok(extract_prompt_output(fin, tool_context)),
            }),
            _ => None,
        },
        Err(error) => Some(PromptEvent::End {
            // TODO: Disambiguate bwn error types so that some errors end the stream and some don't (eg. failed tool calls)
            result: Err(error.to_string()),
        }),
    }
}

pub fn extract_prompt_output(fin: PromptResponse, tool_context: &ToolContext) -> PromptOutput {
    let campaign = tool_context.take_campaign_if_modified();
    PromptOutput {
        new_messages: Transcript::from(fin.messages.unwrap_or_default()),
        campaign: campaign.map(Box::new),
        action: None, // TODO
    }
}
