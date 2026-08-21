use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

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

use crate::engine::{EngineEvent, EnginePromptEvent};
use crate::prompt::{CommandLogEntry, PromptEvent};

#[derive(Debug, Clone)]
pub struct ToolContext {
    campaign: Arc<Mutex<Campaign>>,
    mutated: Arc<AtomicBool>,
    event_tx: Option<UnboundedSender<EnginePromptEvent>>,
}

#[derive(Serialize)]
pub struct CmdToolOutput<T> {
    data: T,
    message: String,
}

impl ToolContext {
    pub fn new(campaign: Campaign, event_tx: Option<UnboundedSender<EnginePromptEvent>>) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
            event_tx,
        }
    }

    pub fn invoke<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<CmdToolOutput<T::OutputData>, CmdToolError> {
        let icon = cmd.icon().to_string();
        let summary = cmd.summary(&args);
        let mut lock = self.campaign.lock().unwrap();

        let (result, mutation) = match cmd.invoke(args, &lock) {
            Ok(output) => (
                Ok(CmdToolOutput {
                    data: output.data,
                    message: output.message,
                }),
                output.mutation,
            ),
            Err(error) => (Err(CmdToolError::CommandFailed(error)), None),
        };

        let mutated = if let Some(mutation) = mutation {
            mutation.apply(&mut lock);
            self.mutated.store(true, Ordering::Relaxed);
            true
        } else {
            false
        };

        if let Some(tx) = &self.event_tx {
            let log_entry = CommandLogEntry {
                name: T::CMD_NAME.to_string(),
                icon,
                summary,
                success: result.is_ok(),
                mutated,
                message: match &result {
                    Ok(output) => output.message.clone(),
                    Err(error) => error.to_string(),
                },
                data: if let Ok(output) = &result
                    && let Ok(json) = serde_json::to_value(&output.data)
                {
                    Some(json)
                } else {
                    None
                },
            };
            let _ = tx.unbounded_send(EngineEvent::Command { log_entry }.into());
        }

        result
    }

    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.mutated
            .load(Ordering::Relaxed)
            .then(|| self.campaign.lock().unwrap().clone())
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

    type Output = CmdToolOutput<T::OutputData>;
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
    /// The prompt for the agent to call.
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
        // Acquire the global worker lock first.
        // This ensures worker tool calls are always executed sequentially, even if the model attempts parallel tool calls.
        // Our infra currently doesn't handle parallel workers well so this is essential for safety.
        // Lock must be kept alive for the duration of the tool call.
        let _lock = WORKER_LOCK.lock().await;

        let tool_cx: &ToolContext = extensions
            .get()
            .ok_or(WorkerToolError::MissingToolContext)?;

        if let Some(tx) = &tool_cx.event_tx {
            tx.unbounded_send(
                EngineEvent::WorkerStackPush {
                    name: self.name.clone(),
                    prompt: args.prompt.clone(),
                }
                .into(),
            )
            .ok();

            let mut stream = self
                .agent
                .stream_prompt(args.prompt)
                .tool_extensions(extensions.clone())
                .await;

            let mut final_text = String::new();
            while let Some(item) = stream.next().await {
                // Capture final response, suppress End forwarding
                if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
                    final_text = resp.output.clone();
                }
                if let Some(event) = crate::prompt::map_to_event(item, tool_cx)
                    && !matches!(event, PromptEvent::End { .. })
                {
                    tx.unbounded_send(event.into()).ok();
                }
            }

            tx.unbounded_send(EngineEvent::WorkerStackPop.into()).ok();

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
