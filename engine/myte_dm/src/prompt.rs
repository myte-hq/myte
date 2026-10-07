//! Input and output types for LLM prompting

use std::collections::HashMap;

use myte_core::campaign::Campaign;
use rig::agent::MultiTurnStreamItem;
use rig::completion::PromptError;
use rig::message::AssistantContent;
use rig::streaming::{Item, Part, PartKind, StreamEvent};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::message::{Message, Reasoning, ToolCall, ToolResult, import_rig_messages};
use crate::persona::{Persona, masters};
use crate::round::{CommandRecord, RoundLedger, RoundState};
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
        /// Engine-minted reasoning block identifier, correlating deltas of one block.
        id: Option<String>,
        /// The reasoning fragment.
        reasoning: String,
    },
    /// The agent has emitted a full reasoning block, carrying the complete
    /// structured reasoning content that deltas can't reconstruct.
    ReasoningBlock {
        /// The full reasoning block.
        reasoning: Reasoning,
    },
    /// The agent has started constructing a tool call.
    ToolCallBegin {
        /// Stream correlation key of the call. A provider call ID arrives
        /// only once the call completes, on the following
        /// [`PromptEvent::ToolCall`].
        id: String,
        /// Name of the tool being called.
        name: String,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is filling in tool call args.
    ToolCallDelta {
        /// Stream correlation key of the call.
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
    /// The agent loop has routed a tool call of a committed model turn to execution.
    #[serde(rename_all = "camelCase")]
    ToolExecution {
        /// The tool call being executed.
        tool_call: ToolCall,
        /// Engine-internal ID for correlating tool call events.
        internal_call_id: String,
    },
    /// The agent is done running a tool call.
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

/// Map a `rig` agent stream to myte [`PromptEvent`]s.
///
/// `rig` correlates streamed content by stream part, not by tool call id:
/// a tool call part opens under a name, grows with argument fragments and
/// only carries its provider call id once it ends. The mapper therefore
/// mints one engine correlation key per part and stamps it onto every
/// event of that call: begin, deltas, the finished call, and its result.
/// One mapper lives per agent stream.
#[derive(Default)]
pub struct StreamMapper {
    /// Open stream parts and their engine correlation keys.
    parts: HashMap<Part, String>,
    /// Finished tool call ids and the correlation key of their stream part.
    calls: HashMap<String, String>,
}

impl StreamMapper {
    /// Map a single `rig` agent stream item to a potential myte `PromptEvent`.
    pub fn map_to_event(
        &mut self,
        stream_item: Result<MultiTurnStreamItem, PromptError>,
    ) -> Option<PromptEvent> {
        match stream_item {
            Ok(stream_item) => self.map_item(stream_item),
            Err(error) => Some(PromptEvent::Error {
                message: error.to_string(),
            }),
        }
    }

    fn map_item(&mut self, stream_item: MultiTurnStreamItem) -> Option<PromptEvent> {
        match stream_item {
            // LLM items
            MultiTurnStreamItem::StreamAssistantItem(item) => self.map_stream_item(item),
            MultiTurnStreamItem::CompletionCall(call) => Some(PromptEvent::Usage {
                usage: TokenUsage::from(call.usage),
            }),

            // Tool exec handling
            MultiTurnStreamItem::ToolCall { tool_call } => {
                let mut tool_call = ToolCall::from(tool_call);
                tool_call.internal_call_id = self.correlate(&tool_call.id);
                Some(PromptEvent::ToolExecution {
                    internal_call_id: tool_call.internal_call_id.clone(),
                    tool_call,
                })
            }
            MultiTurnStreamItem::ToolResult { tool_result } => {
                let mut tool_result = ToolResult::from(tool_result);
                tool_result.internal_call_id = self.correlate(&tool_result.id);
                Some(PromptEvent::ToolResult {
                    internal_call_id: tool_result.internal_call_id.clone(),
                    tool_result,
                })
            }
            // Execution confirmations arrive with their results, after the
            // whole tool batch settles; the ToolCall event already covered
            // execution start.
            MultiTurnStreamItem::ToolExecutionCommitted { .. } => None,
            // No myte hook rejects a turn, so the loop never retries one.
            MultiTurnStreamItem::ModelTurnRetried { .. } => None,

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::FinalResponse {
                new_messages: import_rig_messages(fin.messages),
                usage: TokenUsage::from(fin.usage),
            }),
            // Non-exhaustive enum: the match handles all current existing cases,
            // but for future rig updates, a panic is appropirate on unknown variants.
            _ => todo!(),
        }
    }

    fn map_stream_item(&mut self, item: Item<StreamEvent>) -> Option<PromptEvent> {
        let Item::Event(event) = item else {
            // Unknown provider payloads are discarded.
            return None;
        };
        match event {
            StreamEvent::Start {
                part,
                kind: PartKind::ToolCall,
                name,
            } => {
                // A tool call opens once its tool is named.
                let name = name.expect("a tool call part opens with its tool named");
                let key = nanoid::nanoid!();
                self.parts.insert(part, key.clone());
                Some(PromptEvent::ToolCallBegin {
                    id: key.clone(),
                    name: name.to_string(),
                    internal_call_id: key,
                })
            }
            StreamEvent::Start { .. } => None,
            StreamEvent::Text { text, .. } => Some(PromptEvent::TextDelta { text }),
            StreamEvent::Reasoning { part, text } => {
                let id = self.reasoning_key(part);
                Some(PromptEvent::ReasoningDelta {
                    id: Some(id),
                    reasoning: text,
                })
            }
            StreamEvent::Arguments { part, json } => {
                let key = self.tool_key(part);
                Some(PromptEvent::ToolCallDelta {
                    id: key.clone(),
                    text: json,
                    internal_call_id: key,
                })
            }
            StreamEvent::End { part, content } => self.map_part_end(part, content),
        }
    }

    fn map_part_end(&mut self, part: Part, content: AssistantContent) -> Option<PromptEvent> {
        match content {
            AssistantContent::ToolCall(tool_call) => {
                let mut tool_call = ToolCall::from(tool_call);
                let key = self.parts.remove(&part).unwrap_or_else(|| {
                    // No Begin event was mapped (e.g. an unstreamed call);
                    // correlate everything that follows by the call id.
                    nanoid::nanoid!()
                });
                self.calls.insert(tool_call.id.clone(), key.clone());
                tool_call.internal_call_id = key.clone();
                Some(PromptEvent::ToolCall {
                    tool_call,
                    internal_call_id: key,
                })
            }
            AssistantContent::Reasoning(reasoning) => {
                let key = self.parts.remove(&part);
                Some(PromptEvent::ReasoningBlock {
                    reasoning: Reasoning {
                        id: key,
                        text: reasoning.text,
                        redacted: reasoning.redacted,
                    },
                })
            }
            // Text deltas already covered the content; images and provider
            // items are not mirrored.
            _ => None,
        }
    }

    /// The engine correlation key of a tool call's stream part.
    fn tool_key(&mut self, part: Part) -> String {
        self.parts.get(&part).cloned().unwrap_or_default()
    }

    /// The engine correlation key of a reasoning part, minted on first delta.
    fn reasoning_key(&mut self, part: Part) -> String {
        self.parts
            .entry(part)
            .or_insert_with(|| nanoid::nanoid!())
            .clone()
    }

    /// The engine correlation key of a call by its provider id, minting a
    /// fresh key for calls that never streamed.
    fn correlate(&mut self, call_id: &str) -> String {
        self.calls
            .get(call_id)
            .cloned()
            .unwrap_or_else(|| nanoid::nanoid!())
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
