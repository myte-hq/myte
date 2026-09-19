//! Input and output types for LLM prompting

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::{Command, CommandError, CommandResult};
use rig_core::agent::{MultiTurnStreamItem, StreamingError};
use rig_core::streaming::{StreamedAssistantContent, StreamedUserContent, ToolCallDeltaContent};
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::acting::CharacterAction;
use crate::config::Config;
use crate::message::{Message, Reasoning, ToolCall, ToolResult, import_rig_messages};
use crate::persona::{Persona, masters};
use crate::tools::WorkerId;

/// Collects data required for LLM prompting using the engine's custom agent loop.
#[derive(Clone, Serialize, Deserialize, TS)]
pub struct PromptInput {
    pub mode: PromptMode,
    pub history: Vec<Message>,
    pub campaign: Campaign,
}

#[derive(Clone, Debug)]
pub struct AgentContext {
    pub model_id: String,
    pub preamble: String,
    pub docs: Vec<String>,
}

impl PromptInput {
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
    Edit { message: String },

    /// Open table discussion with the main intent of committing a player action for the current turn.
    /// (read-only tools + commit action; judge and helper (what *can* you do?))
    /// A `CharacterAction` can be provided to indicate to the LLM that an action has already been picked for this turn, but not yet committed.
    #[serde(rename_all = "camelCase")]
    Discuss {
        message: String,
        action: Option<CharacterAction>,
        // TODO: A decent (if not a bit vebose) place to store
        // session-known relevant details like player-character links and turn order.
    },

    /// Resolves a player turn with the dungeon master (full DM toolkit; allowed to edit campaign and story; extensive game engine knowledge)
    Commit { action: CharacterAction },
}

impl PromptMode {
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
        text: String,
    },
    /// The agent has emitted reasoning tokens, i.e. "thinking".
    ReasoningDelta {
        id: Option<String>,
        reasoning: String,
    },
    /// The agent has emitted a full reasoning block, carrying full
    /// structured reasoning content that deltas can't reconstruct.
    ReasoningBlock {
        reasoning: Reasoning,
    },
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
    Error {
        message: String,
    },
    /// The agent is done streaming.
    #[serde(rename_all = "camelCase")]
    FinalResponse {
        new_messages: Vec<Message>,
    },
}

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
    pub command_log: Vec<CommandLogEntry>,
    /// Used only by the Action Assistant persona when the DM and
    /// player agree on a character action for a turn.
    pub action: Option<CharacterAction>,
}

/// An user-facing info dump of what happened to the campaign after a command invocation.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CommandLogEntry {
    /// ID of the worker that executed the command
    pub worker_id: Option<WorkerId>,
    /// Command name, snake_case
    pub name: String,
    /// Command icon(s)
    pub icon: String,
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

impl CommandLogEntry {
    pub fn new<T: Serialize>(
        name: String,
        icon: String,
        summary: String,
        worker_id: Option<WorkerId>,
        result: &CommandResult<T>,
    ) -> Self {
        Self {
            worker_id,
            name,
            icon,
            summary,
            success: result.is_ok(),
            mutated: result.as_ref().is_ok_and(|res| res.mutation.is_some()),
            message: match &result {
                Ok(result) => result.message.to_string(),
                Err(error) => error.to_string(),
            },
            data: if let Ok(result) = &result
                && let Ok(json) = serde_json::to_value(&result.data)
            {
                Some(json)
            } else {
                None
            },
        }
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

            MultiTurnStreamItem::FinalResponse(fin) => Some(PromptEvent::FinalResponse {
                new_messages: import_rig_messages(fin.messages.unwrap_or_default()),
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

pub fn extract_prompt_output(
    new_messages: Vec<Message>,
    prompt_context: &PromptContext,
) -> PromptOutput {
    let campaign = prompt_context.take_campaign_if_modified();
    let command_log = prompt_context.get_command_log();
    let worker_messages = prompt_context.get_worker_messages();
    PromptOutput {
        new_messages,
        worker_messages,
        campaign: campaign.map(Box::new),
        command_log,
        action: None, // TODO
    }
}

/// Context held alive for the full duration of a master agent prompt.
/// Use cases:
/// - Accumulating campaign mutations from command tool calls.
/// - Constructing a rich [`crate::prompt::PromptOutput`] at the end.
/// - Building worker agents on-demand from most recent campaign context.
#[derive(Debug, Clone)]
pub struct PromptContext {
    /// Tera instance used to generate fresh agent context on-demand.
    tera: Arc<Tera>,
    /// Engine config used to start this prompt.
    config: Arc<Config>,
    /// The campaign that agent command tools are allowed to modify.
    campaign: Arc<Mutex<Campaign>>,
    /// Flag flipped to true on campaign mutation.
    mutated: Arc<AtomicBool>,
    /// Command log accumulator for final prompt output.
    cmd_log_accum: Arc<Mutex<Vec<CommandLogEntry>>>,
    /// Final text accumulator for workers, gathered from their End events.
    worker_message_accum: Arc<Mutex<HashMap<WorkerId, Vec<Message>>>>,
}

impl PromptContext {
    pub fn new(tera: Arc<Tera>, config: Arc<Config>, campaign: Campaign) -> Self {
        Self {
            tera,
            config,
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
            cmd_log_accum: Arc::new(Mutex::new(Vec::new())),
            worker_message_accum: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn render_agent_context(&self, persona: &Persona) -> Result<AgentContext, tera::Error> {
        let tera_cx = self.with_campaign(|c| {
            let mut tera_cx = tera::Context::new();
            tera_cx.insert("campaign", c);
            tera_cx
        });

        let model_id = if persona.is_master() {
            &self.config.master_model_id
        } else {
            &self.config.worker_model_id
        }
        .clone();
        let preamble = self.tera.render(persona.preamble.as_ref(), &tera_cx)?;
        let context = persona
            .context
            .iter()
            .map(|doc| self.tera.render(doc.as_ref(), &tera_cx))
            .collect::<Result<Vec<String>, _>>()?;

        Ok(AgentContext {
            model_id,
            preamble,
            docs: context,
        })
    }

    pub fn tera(&self) -> &Tera {
        &self.tera
    }

    /// Get an owned clone of the stored campaign.
    pub fn get_campaign(&self) -> Campaign {
        self.campaign.lock().unwrap().clone()
    }

    /// Peek at stored campaign by locking the inner mutex.
    /// Allows extracting data from the campaign without a full clone.
    pub fn with_campaign<T>(&self, f: impl FnOnce(&Campaign) -> T) -> T {
        f(&self.campaign.lock().unwrap())
    }

    pub fn is_campaign_modified(&self) -> bool {
        self.mutated.load(Ordering::Relaxed)
    }

    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.is_campaign_modified()
            .then(|| self.campaign.lock().unwrap().clone())
    }

    /// Get an owned clone of the stored command log.
    pub fn get_command_log(&self) -> Vec<CommandLogEntry> {
        self.cmd_log_accum.lock().unwrap().clone()
    }

    /// Get an owned clone of the stored worker message output.
    pub fn get_worker_messages(&self) -> HashMap<WorkerId, Vec<Message>> {
        self.worker_message_accum.lock().unwrap().clone()
    }

    /// Invoke a command, potentially modifying the stored campaign.
    pub fn invoke<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
        worker_id: Option<WorkerId>,
    ) -> (Result<T::OutputData, CommandError>, CommandLogEntry) {
        let mut lock = self.campaign.lock().unwrap();

        let icon = cmd.icon().to_string();
        let summary = cmd.summary(&args);
        let result = cmd.invoke(args, &lock);
        let log_entry =
            CommandLogEntry::new(T::CMD_NAME.to_string(), icon, summary, worker_id, &result);
        self.cmd_log_accum.lock().unwrap().push(log_entry.clone());

        let (data_or_error, mutation) = match result {
            Ok(output) => (Ok(output.data), output.mutation),
            Err(error) => (Err(error), None),
        };

        if let Some(mutation) = mutation {
            mutation.apply(&mut lock);
            self.mutated.store(true, Ordering::Relaxed);
        }

        (data_or_error, log_entry)
    }

    pub fn add_worker_messages(&self, worker_id: WorkerId, messages: Vec<Message>) {
        self.worker_message_accum
            .lock()
            .unwrap()
            .insert(worker_id, messages);
    }
}
