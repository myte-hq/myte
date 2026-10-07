//! Input and output types for LLM prompting

use std::collections::HashMap;

use myte_core::campaign::Campaign;
use rig_core::agent::{MultiTurnStreamItem, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, StreamedUserContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::message::{Message, Reasoning, ToolCall, ToolResult, import_rig_messages};
use crate::persona::{Persona, masters};
use crate::round::{CommandRecord, RoundLedger, RoundState, ToolOutcomeLog};
use crate::tools::WorkerId;
use crate::usage::TokenUsage;

/// Collects data required for LLM prompting using the engine's custom agent loop.
#[derive(Clone, Serialize, Deserialize, TS)]
pub struct PromptInput {
    /// Game mode of this prompt; picks the master persona. See [`PromptMode`].
    pub mode: PromptMode,
    /// Completed chat history. Pass only finished messages, never a partial stream transcript.
    pub history: Vec<Message>,
    /// Campaign snapshot the prompt operates on.
    pub campaign: Campaign,
}

impl PromptInput {
    /// New prompt input from a mode, a chat history and a campaign snapshot.
    pub fn new(mode: PromptMode, history: Vec<Message>, campaign: Campaign) -> Self {
        Self {
            mode,
            history,
            campaign,
        }
    }
}

/// Input message variants - used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run. This is the "game mode" lever for the DM
#[derive(Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PromptMode {
    /// Prompt the lore assistant to inspect or edit campaign; does not advance the story.
    /// (no gameplay driving tools; worldbuilding assistant framework)
    Edit {
        /// Message from the user to the lore assistant.
        message: String,
    },

    /// Open table discussion with the main intent of committing a player action for the current turn.
    /// (read-only tools + commit action; judge and helper (what *can* you do?))
    /// A `CharacterAction` can be provided to indicate to the LLM that an action has already been picked for this turn, but not yet committed.
    #[serde(rename_all = "camelCase")]
    Discuss {
        /// Message from the user to the action assistant.
        message: String,
        /// A player action already picked for this turn, but not yet committed.
        action: Option<CharacterAction>,
        // TODO: A decent (if not a bit vebose) place to store
        // session-known relevant details like player-character links and turn order.
    },

    /// Resolves a player turn with the dungeon master (full DM toolkit; allowed to edit campaign and story; extensive game engine knowledge)
    Commit {
        /// The player action to resolve this turn with.
        action: CharacterAction,
    },
}

impl PromptMode {
    /// Plain text form of this prompt input, as sent to the master agent.
    pub fn as_input_text(&self) -> String {
        match self {
            PromptMode::Edit { message } => message.to_string(),
            PromptMode::Discuss { message, action } => {
                if let Some(action) = action {
                    format!("{} {}", message, action)
                } else {
                    message.to_string()
                }
            }
            PromptMode::Commit { action } => action.to_string(),
        }
    }

    /// Build the master persona that orchestrates this prompt mode. See [`masters`].
    pub fn build_persona(&self) -> Persona {
        match self {
            PromptMode::Edit { .. } => masters::lore_assistant(),
            PromptMode::Discuss { .. } => masters::action_assistant(),
            PromptMode::Commit { .. } => masters::dungeon_master(),
        }
    }
}

/// An union type expressing streaming events coming from `rig`.
///
/// The events can be folded together to display agent output on the fly, but do not carry full
/// detail. Because of this, when the End event arrives, it's best practice to drop the
/// accumulated stream transcript and instead append what arrives in `new_messages` to the full history.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PromptEvent {
    /// The agent has emitted normal text tokens.
    TextDelta {
        /// The emitted text fragment.
        text: String,
    },
    /// The agent has emitted reasoning tokens, i.e. "thinking".
    ReasoningDelta {
        /// Provider reasoning identifier, when supplied.
        id: Option<String>,
        /// The reasoning fragment.
        reasoning: String,
    },
    /// The agent has emitted a full reasoning block, carrying full
    /// structured reasoning content that deltas can't reconstruct.
    ReasoningBlock {
        /// The full reasoning block.
        reasoning: Reasoning,
    },
    /// The agent has started constructing a tool call.
    ToolCallBegin {
        /// Provider-supplied tool call ID.
        id: String,
        /// Name of the tool being called.
        name: String,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is filling in tool call args.
    ToolCallDelta {
        /// Provider-supplied tool call ID.
        id: String,
        /// The arg JSON fragment.
        text: String,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is done constructing a tool call.
    ToolCall {
        /// The finished tool call.
        tool_call: ToolCall,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The engine has executed a tool call.
    #[serde(rename_all = "camelCase")]
    ToolExecution {
        /// The tool call being executed.
        tool_call: ToolCall,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The engine is done running a tool call.
    #[serde(rename_all = "camelCase")]
    ToolResult {
        /// The result of the tool call.
        tool_result: ToolResult,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// A completion request finished; the provider reported token usage for it.
    /// Fires once per provider call, so one agent run emits one per turn.
    #[serde(rename_all = "camelCase")]
    Usage {
        /// Token usage of the completed request.
        usage: TokenUsage,
    },
    /// The provider or the agent loop reported an error.
    Error {
        /// Error description.
        message: String,
    },
    /// The agent is done streaming.
    #[serde(rename_all = "camelCase")]
    FinalResponse {
        /// Transcript of all messages from this agent run.
        /// Authoritative over the folded delta events.
        new_messages: Vec<Message>,
        /// Token usage aggregated over this agent run.
        /// Authoritative over the summed `Usage` events.
        usage: TokenUsage,
    },
}

/// Result of a prompt round. Errors are plain text for now.
pub type PromptResult = std::result::Result<PromptOutput, String>;

/// Final response emitted when a prompt has successfully completed.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PromptOutput {
    /// A transcript of all messages generated by this agent run, starting with the user prompt.
    pub new_messages: Vec<Message>,
    /// Transcripts gathered from each worker run in the round.
    pub worker_messages: HashMap<WorkerId, Vec<Message>>,
    /// Contains a full campaign object in case the agent modified the campaign in any way.
    pub campaign: Option<Box<Campaign>>,
    /// List of commands executed during the agent round.
    pub command_log: Vec<CommandRecord>,
    /// Used only by the Action Assistant persona when the DM and
    /// player agree on a character action for a turn.
    pub action: Option<CharacterAction>,
    /// Token usage of the master agent run.
    /// Zero-valued when the provider reports no usage metrics.
    pub usage: TokenUsage,
    /// Token usage per worker run, keyed by worker ID.
    pub worker_usage: HashMap<WorkerId, TokenUsage>,
}

/// Stamp engine-side tool outcome knowledge onto a prompt event.
///
/// `rig` reports tool failures only through the hook stream; the message
/// stream and the final transcript carry plain text results. This folds the
/// outcomes recorded by [`ToolOutcomeLog`] back onto the two events that
/// carry tool results: streamed [`PromptEvent::ToolResult`] items (paired by
/// stream correlation id) and the imported transcript of a
/// [`PromptEvent::FinalResponse`] (paired by provider call id and result text).
pub fn stamp_prompt_outcomes(ev: &mut PromptEvent, log: &ToolOutcomeLog) {
    match ev {
        PromptEvent::ToolResult {
            tool_result,
            internal_call_id,
        } => {
            tool_result.is_error = log.is_error(internal_call_id);
        }
        PromptEvent::FinalResponse { new_messages, .. } => log.stamp_messages(new_messages),
        _ => {}
    }
}

/// Map a single `rig` agent stream item to a potential myte `PromptEvent`.
pub fn map_to_event<R>(
    stream_item: Result<MultiTurnStreamItem<R>, StreamingError>,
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
                } => {
                    // Stamp the correlation key onto the call itself so any
                    // consumer folding events into messages keeps the pairing.
                    let mut tool_call = ToolCall::from(tool_call);
                    tool_call.internal_call_id = internal_call_id.clone();
                    Some(PromptEvent::ToolCall {
                        tool_call,
                        internal_call_id,
                    })
                }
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
            MultiTurnStreamItem::CompletionCall(call) => Some(PromptEvent::Usage {
                usage: TokenUsage::from(call.usage),
            }),

            // Tool exec handling (tools return "user items")
            MultiTurnStreamItem::ToolExecutionStart {
                tool_call,
                internal_call_id,
            } => {
                let mut tool_call = ToolCall::from(tool_call);
                tool_call.internal_call_id = internal_call_id.clone();
                Some(PromptEvent::ToolExecution {
                    tool_call,
                    internal_call_id,
                })
            }
            MultiTurnStreamItem::StreamUserItem(StreamedUserContent::ToolResult {
                tool_result,
                internal_call_id,
            }) => {
                let mut tool_result = ToolResult::from(tool_result);
                tool_result.internal_call_id = internal_call_id.clone();
                Some(PromptEvent::ToolResult {
                    tool_result,
                    internal_call_id,
                })
            }

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::FinalResponse {
                new_messages: import_rig_messages(fin.messages.unwrap_or_default()),
                usage: TokenUsage::from(fin.usage),
            }),
            // Non-exhaustive enum: the match handles all current existing cases,
            // but for future rig updates, a panic is appropirate on unknown variants.
            _ => todo!(),
        },
        Err(error) => Some(PromptEvent::Error {
            message: error.to_string(),
        }),
    }
}

/// Collect the authoritative end-of-round output: the message transcript,
/// worker transcripts, token usage per agent, the modified campaign (if the
/// agent changed it) and the command log.
pub fn extract_prompt_output(
    new_messages: Vec<Message>,
    usage: TokenUsage,
    state: &RoundState,
    ledger: &RoundLedger,
) -> PromptOutput {
    PromptOutput {
        new_messages,
        worker_messages: ledger.get_worker_transcripts(),
        campaign: state.take_campaign_if_modified().map(Box::new),
        command_log: ledger.get_command_log(),
        action: None, // TODO
        usage,
        worker_usage: ledger.get_worker_usage(),
    }
}
