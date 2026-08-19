use futures::stream::BoxStream;
use myte_core::campaign::Campaign;
use rig_core::agent::{MultiTurnStreamItem, PromptResponse, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, StreamedUserContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::persona::{Persona, masters, workers};
use crate::tools::ToolContext;
use crate::transcript::{Reasoning, ToolCall, ToolResult, Transcript};

/// Collects data required for prompting a Harness.
pub struct Prompt {
    pub input: PromptInput,
    pub history: Transcript,
    pub campaign: Campaign,
}

impl Prompt {
    pub fn new(input: PromptInput, history: Transcript, campaign: Campaign) -> Self {
        Self {
            input,
            history,
            campaign,
        }
    }
}

/// Input message variants - used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run.
#[derive(Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PromptInput {
    /// Prompt the loremaster assistant to inspect or edit campaign; does not advance the story.
    /// (no gameplay driving tools; worldbuilding assistant framework)
    Lore { message: String },

    /// Open table discussion with the main intent of committing a player action for the current turn.
    /// (read-only tools + commit action; judge and helper (what *can* you do?))
    /// A `CharacterAction` can be provided to indicate to the LLM that an action has already been picked for this turn, but not yet committed.
    #[serde(rename_all = "camelCase")]
    Turn {
        message: String,
        action: Option<CharacterAction>,
        // TODO: A decent (if not a bit vebose) place to store
        // session-known relevant details like player-character links and turn order.
    },

    /// Resolves a player turn with the dungeon master (full DM toolkit; allowed to edit campaign and story; extensive game engine knowledge)
    CommitTurn { action: CharacterAction },
}

impl std::fmt::Display for PromptInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PromptInput::Lore { message } => write!(f, "{}", message),
            PromptInput::Turn { message, action } => {
                if let Some(action) = action {
                    write!(f, "{} {}", message, action)
                } else {
                    write!(f, "{}", message)
                }
            }
            PromptInput::CommitTurn { action } => write!(f, "{}", action),
        }
    }
}

impl PromptInput {
    pub fn persona(&self) -> Persona {
        match self {
            PromptInput::Lore { .. } => masters::lore_assistant(),
            PromptInput::Turn { .. } => masters::action_assistant(),
            PromptInput::CommitTurn { .. } => masters::dungeon_master(),
        }
    }
}

/// A stream of LLM and game engine output created by prompting the harness.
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
    ToolCallBegin {
        id: String,
        name: String,
        internal_call_id: String,
    },
    /// The agent is filling in tool call args.
    ToolCallDelta {
        id: String,
        text: String,
        internal_call_id: String,
    },
    /// The agent is done constructing a tool call.
    ToolCall {
        tool_call: ToolCall,
        internal_call_id: String,
    },
    /// The engine has executed a tool call.
    #[serde(rename_all = "camelCase")]
    ToolExecution {
        tool_call: ToolCall,
        internal_call_id: String,
    },
    /// The engine is done running a tool call.
    #[serde(rename_all = "camelCase")]
    ToolResult {
        tool_result: ToolResult,
        internal_call_id: String,
    },
    /// The engine has executed a campaign command.
    /// These events are not part of the transcript; they are independent in order to be able to
    /// stream the commands executed by otherwise "silent" sub-agents.
    EngineCommand { log_entry: CommandLogEntry },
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
    // TODO: Consider also collect command output, otherwise they are only accessible in streaming mode.
}

/// An user-facing info dump of what happened to the campaign after a command invocation.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CommandLogEntry {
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
    /// On success, carries command output data as JSON
    #[ts(type = "unknown | null")]
    pub data: Option<serde_json::Value>,
}

/// Map a single `rig` agent stream item to a potential myte `PromptEvent`.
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
                StreamedAssistantContent::ToolCallDelta {
                    id,
                    internal_call_id,
                    content,
                } => match content {
                    ToolCallDeltaContent::Name(name) => Some(PromptEvent::ToolCallBegin {
                        id,
                        name,
                        internal_call_id,
                    }),
                    ToolCallDeltaContent::Delta(text) => Some(PromptEvent::ToolCallDelta {
                        id,
                        text,
                        internal_call_id,
                    }),
                },
                StreamedAssistantContent::ToolCall {
                    tool_call,
                    internal_call_id,
                } => Some(PromptEvent::ToolCall {
                    tool_call: tool_call.into(),
                    internal_call_id,
                }),
                StreamedAssistantContent::Reasoning(reasoning) => {
                    Some(PromptEvent::ReasoningBlock {
                        reasoning: Reasoning::from(reasoning),
                    })
                }
                // Final provider response object is generic to provider and we don't care about it here
                StreamedAssistantContent::Final(..) => None,
                // Unknown content is discarded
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
            // Non-exhaustive enum: the match handles all current existing cases,
            // but for future rig updates, a panic is appropirate on unknown variants.
            _ => todo!(),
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
