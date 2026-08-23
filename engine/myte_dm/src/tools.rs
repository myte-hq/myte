use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use derive_more::Display;
use futures::StreamExt;
use futures::channel::mpsc::UnboundedSender;
use futures::lock::Mutex as AsyncMutex;
use myte_core::campaign::Campaign;
use myte_core::command::{self, Command};
use rig_core::agent::{Agent, MultiTurnStreamItem};
use rig_core::prelude::{CompletionModel, Prompt, PromptError, StreamingPrompt};
use rig_core::tool::{Tool, ToolCallExtensions};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::engine::{EngineEvent, EnginePromptEvent};
use crate::message::{Message, import_rig_messages};
use crate::prompt::CommandLogEntry;

#[derive(Debug, Clone)]
pub struct ToolContext {
    /// The campaign that agent command tools are allowed to modify.
    campaign: Arc<Mutex<Campaign>>,
    /// Flag flipped to true on campaign mutation.
    mutated: Arc<AtomicBool>,
    /// Event sender for streaming.
    event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    /// Command log accumulator for final prompt output.
    cmd_log_accum: Arc<Mutex<Vec<CommandLogEntry>>>,
    /// Final text accumulator for workers, gathered from their End events.
    worker_message_accum: Arc<Mutex<HashMap<WorkerId, Vec<Message>>>>,
    /// The worker ID of the agent that owns this tool context.
    /// `None` for the master agent.
    current_worker_id: Option<WorkerId>,
}

impl ToolContext {
    pub fn new(campaign: Campaign, event_tx: Option<UnboundedSender<EnginePromptEvent>>) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
            event_tx,
            cmd_log_accum: Arc::new(Mutex::new(Vec::new())),
            worker_message_accum: Arc::new(Mutex::new(HashMap::new())),
            current_worker_id: None,
        }
    }

    pub fn with_worker_id(mut self, id: WorkerId) -> Self {
        self.current_worker_id = Some(id);
        self
    }

    pub fn current_worker_id(&self) -> Option<WorkerId> {
        self.current_worker_id
    }

    pub fn invoke<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<T::OutputData, CmdToolError> {
        let icon = cmd.icon().to_string();
        let summary = cmd.summary(&args);
        let mut lock = self.campaign.lock().unwrap();

        let (result, mutation) = match cmd.invoke(args, &lock) {
            Ok(output) => (Ok((output.data, output.message)), output.mutation),
            Err(error) => (Err(CmdToolError::CommandFailed(error)), None),
        };

        let mutated = if let Some(mutation) = mutation {
            mutation.apply(&mut lock);
            self.mutated.store(true, Ordering::Relaxed);
            true
        } else {
            false
        };

        let log_entry = CommandLogEntry {
            worker_id: self.current_worker_id(),
            name: T::CMD_NAME.to_string(),
            icon,
            summary,
            success: result.is_ok(),
            mutated,
            message: match &result {
                Ok((_, message)) => message.to_string(),
                Err(error) => error.to_string(),
            },
            data: if let Ok((data, _)) = &result
                && let Ok(json) = serde_json::to_value(data)
            {
                Some(json)
            } else {
                None
            },
        };

        if let Some(tx) = &self.event_tx {
            let log_entry = log_entry.clone();
            let _ = tx.unbounded_send(EngineEvent::Command { log_entry }.into());
        }
        self.cmd_log_accum.lock().unwrap().push(log_entry);

        result.map(|(data, _)| data)
    }

    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.mutated
            .load(Ordering::Relaxed)
            .then(|| self.campaign.lock().unwrap().clone())
    }

    pub fn get_command_log(&self) -> Vec<CommandLogEntry> {
        self.cmd_log_accum.lock().unwrap().clone()
    }

    pub fn get_worker_messages(&self) -> HashMap<WorkerId, Vec<Message>> {
        self.worker_message_accum.lock().unwrap().clone()
    }

    pub fn add_worker_messages(&self, worker_id: WorkerId, messages: Vec<Message>) {
        self.worker_message_accum
            .lock()
            .unwrap()
            .insert(worker_id, messages);
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum CmdToolError {
    #[error("Missing DM tool context")]
    MissingToolContext,
    #[error("{0}")]
    CommandFailed(#[from] command::CommandError),
}

#[derive(Default)]
pub struct CmdTool<T> {
    inner: T,
}

impl<T> CmdTool<T> {
    pub fn new(cmd: T) -> Self {
        Self { inner: cmd }
    }
}

impl<T: Command> Tool for CmdTool<T> {
    const NAME: &'static str = T::CMD_NAME;

    type Output = T::OutputData;
    type Error = CmdToolError;
    type Args = T::Args;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        self.inner.parameters().into()
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(CmdToolError::MissingToolContext)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        let tool_cx: &ToolContext = extensions.get().ok_or(CmdToolError::MissingToolContext)?;
        tool_cx.invoke(&self.inner, args)
    }
}

pub struct WorkerTool<M: CompletionModel + 'static> {
    agent: Agent<M>,
    name: String,
    description: String,
}

#[derive(Debug, Display, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "number")]
pub struct WorkerId(u64);
impl WorkerId {
    /// Produce a new unique worker ID.
    pub fn new() -> Self {
        Self(next_worker_id())
        // TODO: Probably just use nanoid man.
    }
}

impl Default for WorkerId {
    fn default() -> Self {
        Self::new()
    }
}

static NEXT_WORKER_ID: AtomicU64 = AtomicU64::new(0);
fn next_worker_id() -> u64 {
    NEXT_WORKER_ID.fetch_add(1, Ordering::Relaxed)
}

impl<M: CompletionModel + 'static> WorkerTool<M> {
    pub fn new(agent: Agent<M>, name: String, description: String) -> Self {
        Self {
            agent,
            name,
            description,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkerToolArgs {
    /// A very short punctual instruction set for the worker agent.
    prompt: String,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkerToolError {
    #[error("Missing DM tool context")]
    MissingToolContext,
    #[error("{0}")]
    PromptError(#[from] PromptError),
}

static WORKER_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));

impl<M: CompletionModel + 'static> Tool for WorkerTool<M> {
    const NAME: &'static str = "worker_tool";

    type Error = WorkerToolError;
    type Args = WorkerToolArgs;
    type Output = String;

    fn name(&self) -> String {
        self.name.clone()
    }

    fn description(&self) -> String {
        format!(
            "
            Prompt a specialized worker to do tasks for you.

            Name: {name}
            Description: {description}
            ",
            name = self.name(),
            description = self.description.clone(),
        )
    }

    fn parameters(&self) -> serde_json::Value {
        json!(schema_for!(WorkerToolArgs))
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(WorkerToolError::MissingToolContext)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        let id = WorkerId::new();

        let tool_cx: &ToolContext = extensions
            .get()
            .ok_or(WorkerToolError::MissingToolContext)?;

        let parent_id = tool_cx.current_worker_id();

        let mut worker_extensions = ToolCallExtensions::new();
        worker_extensions.insert(tool_cx.clone().with_worker_id(id));

        if let Some(tx) = &tool_cx.event_tx {
            tx.unbounded_send(
                EngineEvent::WorkerStart {
                    id,
                    parent_id,
                    name: self.name.clone(),
                    prompt: args.prompt.clone(),
                }
                .into(),
            )
            .ok();

            let mut stream = self
                .agent
                .stream_prompt(args.prompt)
                .tool_extensions(worker_extensions)
                .await;

            let mut final_text = String::new();
            while let Some(item) = stream.next().await {
                if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
                    final_text = resp.output.clone();
                    let worker_messages =
                        import_rig_messages(resp.messages.clone().unwrap_or_default());
                    tool_cx.add_worker_messages(id, worker_messages);
                }
                if let Some(event) = crate::prompt::map_to_event(item) {
                    tx.unbounded_send(EnginePromptEvent::worker_prompt(event, id))
                        .ok();
                }
            }

            tx.unbounded_send(EngineEvent::WorkerEnd { id }.into()).ok();

            Ok(final_text)
        } else {
            // Non-streaming fallback
            self.agent
                .prompt(args.prompt)
                .tool_extensions(extensions.clone())
                .await
                .map_err(WorkerToolError::from)
        }
    }
}
