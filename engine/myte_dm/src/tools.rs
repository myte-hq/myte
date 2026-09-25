//! Agent tools for use in personas

use std::sync::Arc;

use derive_more::Display;
use futures::StreamExt;
use myte_core::command::Command;
use rig_core::agent::MultiTurnStreamItem;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, PromptError, StreamingPrompt};
use rig_core::tool::{Tool, ToolCallExtensions};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::message::import_rig_messages;
use crate::persona::Persona;
use crate::prompt::EventSink;
use crate::round::{AgentFactory, RoundLedger, RoundState};

pub mod context;

/// Per-agent tool environment.
#[derive(Clone)]
pub struct ToolEnv {
    pub worker_id: Option<WorkerId>,
    pub state: Arc<RoundState>,
    pub ledger: Arc<RoundLedger>,
    pub factory: Arc<AgentFactory>,
    pub sink: EventSink,
}

impl ToolEnv {
    /// Return a copy of this context owned by the worker with the given id.
    pub fn with_worker_id(&self, id: &WorkerId) -> Self {
        Self {
            worker_id: Some(id.clone()),
            state: Arc::clone(&self.state),
            ledger: Arc::clone(&self.ledger),
            factory: Arc::clone(&self.factory),
            sink: self.sink.clone(),
        }
    }

    /// Invoke a command on the campaign. Result is split into [`CmdOutput`] / [`CmdFailure`]
    /// to fit the rig tool return value shape.
    pub fn invoke_command<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<CmdOutput<T::Output>, CmdFailure<T::Error>> {
        let (result, log_entry) = self.state.invoke_command(cmd, args, self.worker_id.clone());
        let command_id = log_entry.cmd_id.clone();
        self.ledger.record_command(log_entry.clone());
        self.sink.command(log_entry);

        match result {
            Ok(data) => Ok(CmdOutput { command_id, data }),
            Err(error) => Err(CmdFailure { command_id, error }),
        }
    }
}

/// Tool call result format of a command output.
#[derive(Serialize)]
pub struct CmdOutput<T> {
    /// Unique command identifier string.
    command_id: String,
    /// Command output data.
    data: T,
}

#[derive(Debug, thiserror::Error, Serialize)]
#[error("{error}")]
pub struct CmdFailure<E> {
    /// Unique command identifier string
    command_id: String,
    /// Command output data
    error: E,
}

/// Errors from [`CmdTool`] calls.
#[derive(Debug, thiserror::Error)]
pub enum CmdToolError<E> {
    /// The tool ran without a [`ToolContext`] extension. The engine always provides one.
    #[error("Missing DM agent tool environment")]
    MissingToolEnv,
    /// The wrapped campaign [`Command`] failed.
    #[error("{0}")]
    CommandFailed(#[from] CmdFailure<E>),
}

/// Adapter that exposes a campaign [`Command`] as a `rig` tool.
///
/// Commands are added to personas with [`Persona::with_cmd`](crate::persona::Persona::with_cmd).
/// Invocation runs through the [`ToolContext`] supplied at call time.
#[derive(Default)]
pub struct CmdTool<T> {
    inner: T,
}

impl<T> CmdTool<T> {
    /// Wrap a command as a tool.
    pub fn new(cmd: T) -> Self {
        Self { inner: cmd }
    }
}

impl<T: Command> Tool for CmdTool<T> {
    const NAME: &'static str = T::CMD_NAME;

    type Output = CmdOutput<T::Output>;
    type Error = CmdToolError<T::Error>;
    type Args = T::Args;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        self.inner.parameters().into()
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(CmdToolError::MissingToolEnv)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        let env: &ToolEnv = extensions.get().ok_or(CmdToolError::MissingToolEnv)?;
        env.invoke_command(&self.inner, args)
            .map_err(CmdToolError::CommandFailed)
    }
}

/// Unique identifier of a single worker agent run.
/// Serialized as a plain string in TypeScript bindings.
#[derive(Debug, Display, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct WorkerId(String);
impl WorkerId {
    /// Produce a new unique worker ID.
    pub fn new() -> Self {
        Self(nanoid::nanoid!(6))
    }
}

impl Default for WorkerId {
    fn default() -> Self {
        Self::new()
    }
}

/// Rig tool representing a callable worker agent.
/// Stores enough context to be able to construct a new agent from a persona at tool call time,
/// so that the context docs are ensured up-to-date. Stale campaign context = bad agent decisions.
pub struct WorkerTool<C: CompletionClient + 'static> {
    persona_builder: fn() -> Persona,
    client: Arc<C>,
    name: &'static str,
    description: &'static str,
}

impl<C: CompletionClient + 'static> WorkerTool<C> {
    /// New worker tool from a persona builder function.
    /// Builds the persona once to capture its name and description.
    pub fn new(persona_builder: fn() -> Persona, client: Arc<C>) -> Self {
        let persona = persona_builder();
        Self {
            persona_builder,
            client,
            name: persona.name,
            description: persona.description,
        }
    }
}

/// Args for [`WorkerTool`]; written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkerToolArgs {
    /// An user-facing title for this task.
    title: String,
    /// A short punctual instruction set for the worker agent.
    prompt: String,
}

/// Errors from [`WorkerTool`] calls.
#[derive(Debug, thiserror::Error)]
pub enum WorkerToolError {
    /// The tool ran without a [`ToolContext`] extension. The engine always provides one.
    #[error("Missing DM agent tool environment")]
    MissingToolEnv,
    /// The worker agent prompt failed.
    #[error("{0}")]
    PromptError(#[from] PromptError),
    /// Rendering the context templates of the worker failed.
    #[error("{0}")]
    TeraError(#[from] tera::Error),
}

// static WORKER_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));

impl<C> Tool for WorkerTool<C>
where
    C: CompletionClient + Send + Sync + 'static,
{
    const NAME: &'static str = "worker_tool";

    type Error = WorkerToolError;
    type Args = WorkerToolArgs;
    type Output = String;

    fn name(&self) -> String {
        self.name.to_lowercase()
    }

    fn description(&self) -> String {
        format!(
            "
            Prompt a specialized worker to do tasks for you.

            Name: {name}
            Description: {description}
            ",
            name = self.name,
            description = self.description,
        )
    }

    fn parameters(&self) -> serde_json::Value {
        json!(schema_for!(WorkerToolArgs))
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(WorkerToolError::MissingToolEnv)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        // Parallel tool-call guard: lock a global semaphore before running worker agents.
        // Kept alive until end of tool call.
        // NOTE: This locking approach **does not support nested worker calls** - would deadlock.
        // let _guard = WORKER_LOCK.lock().await;

        let id = WorkerId::new();

        let env: &ToolEnv = extensions.get().ok_or(WorkerToolError::MissingToolEnv)?;

        let mut worker_extensions = ToolCallExtensions::new();
        worker_extensions.insert(env.with_worker_id(&id));

        let agent = env
            .factory
            .build_agent(self.client.clone(), (self.persona_builder)())?;

        if env.sink.is_live() {
            env.sink.worker_started(
                &id,
                env.worker_id.clone().as_ref(),
                self.name(),
                args.title.clone(),
                args.prompt.clone(),
            );

            let mut stream = agent
                .stream_prompt(args.prompt)
                .tool_extensions(worker_extensions)
                .await;

            let mut final_text = String::new();
            while let Some(item) = stream.next().await {
                if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
                    final_text = resp.output.clone();
                    let worker_messages =
                        import_rig_messages(resp.messages.clone().unwrap_or_default());
                    env.ledger.record_worker_transcript(&id, worker_messages);
                }
                if let Some(event) = crate::prompt::map_to_event(item) {
                    env.sink.worker_prompt_event(event, &id);
                }
            }

            env.sink.worker_ended(&id);

            Ok(final_text)
        } else {
            // Non-streaming fallback
            agent
                .prompt(args.prompt)
                .tool_extensions(worker_extensions)
                .await
                .map_err(WorkerToolError::from)
        }
    }
}
