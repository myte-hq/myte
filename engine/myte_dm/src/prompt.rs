use std::borrow::Cow;

use futures::stream::BoxStream;
use myte_core::campaign::Campaign;
use rig_core::agent::{MultiTurnStreamItem, PromptResponse, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, StreamedUserContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::persona::{Persona, masters};
use crate::tools::ToolContext;
use crate::transcript::{Reasoning, ToolCall, ToolResult, Transcript};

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

/// An union type describing one of many kinds of events emitted by the DM prompting stream.
///
/// The events can be folded together to display agent output on the fly, but do not carry full
/// detail. Because of this, when the End event arrives, it's best practice to drop the
/// accumulated stream transcript and instead append what arrives in `new_messages` to the full history.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PromptEvent {
    /// The agent has emitted normal text tokens.
    TextDelta { text: String },
    /// The agent has emitted reasoning tokens, i.e. "thinking".
    ReasoningDelta {
        id: Option<String>,
        reasoning: String,
    },
    /// The agent has emitted a full reasoning block, carrying full
    /// structured reasoning content that deltas can't reconstruct.
    ReasoningBlock { reasoning: Reasoning },
    /// The agent has started constructing a tool call.
    ToolCallBegin { name: String },
    /// The agent is filling in tool call args.
    ToolCallDelta { text: String },
    /// The agent is done constructing a tool call.
    ToolCallEnd { name: String, args: String },
    /// The engine has executed a tool call.
    ToolExecution {
        tool_call: ToolCall,
        internal_call_id: String,
    },
    /// The engine is done running a tool call.
    ToolResult {
        tool_result: ToolResult,
        internal_call_id: String,
    },
    /// The engine has executed a campaign command.
    /// These events are not part of the transcript; they are independent in order to be able to
    /// stream the commands executed by otherwise "silent" sub-agents.
    EngineCommandOutput { output: CommandOutput },
    /// The agent is done streaming.
    /// Can be due to a critical error, in which case the error variant is emitted.
    End { result: PromptResult },
}

pub type PromptResult = std::result::Result<PromptOutput, String>;

/// Final response emitted when a prompt has successfully completed.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PromptOutput {
    /// A transcript of all messages generated by this agent run, starting with the user prompt.
    pub new_messages: Transcript,
    /// Contains a full campaign object in case the agent modified the campaign in any way.
    pub campaign: Option<Box<Campaign>>,
    /// Used only by the Action Assistant persona when the DM and
    /// player agree on a character action for a turn.
    pub action: Option<CharacterAction>,
}

/// An user-facing info dump of what happened to the campaign after a command invocation.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CommandOutput {
    /// Command name, snake_case
    pub name: String,
    /// Short description of command intent
    pub summary: String,
    /// If the command run was successful
    pub success: bool,
    /// If the command modified the campaign
    pub mutated: bool,
    /// Short message detailing success/error reasons
    pub message: String,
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
                StreamedAssistantContent::ReasoningDelta { id, reasoning } => {
                    Some(PromptEvent::ReasoningDelta { id, reasoning })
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
                StreamedAssistantContent::Reasoning(reasoning) => {
                    Some(PromptEvent::ReasoningBlock {
                        reasoning: Reasoning::from(reasoning),
                    })
                }
                // Final provider response object is generic to provider and we don't care about it here
                StreamedAssistantContent::Final(..) => None,
                // Unknown objects are ignored by intent
                StreamedAssistantContent::Unknown(..) => None,
            },
            // NOTE: Add event branch here for e.g. ticking a frontend usage counter each call instead of at the end..
            MultiTurnStreamItem::CompletionCall(..) => None,

            // Tool exec handling (tools return "user items")
            MultiTurnStreamItem::ToolExecutionStart {
                tool_call,
                internal_call_id,
            } => Some(PromptEvent::ToolExecution {
                tool_call: ToolCall::from(tool_call),
                internal_call_id,
            }),
            MultiTurnStreamItem::StreamUserItem(StreamedUserContent::ToolResult {
                tool_result,
                internal_call_id,
            }) => Some(PromptEvent::ToolResult {
                tool_result: ToolResult::from(tool_result),
                internal_call_id,
            }),

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::End {
                result: Ok(extract_prompt_output(fin, tool_context)),
            }),
            _ => None,
        },
        Err(error) => Some(PromptEvent::End {
            // TODO: Disambiguate bwn error types so that some errors end the stream and some don't
            // (failed tool calls should continue streaming)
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
