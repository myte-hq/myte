//! Agent tools for use in personas

use std::sync::Arc;

use derive_more::Display;
use futures::StreamExt;
use myte_core::command::Command;
use myte_core::document::Document;
use rig_core::agent::MultiTurnStreamItem;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, PromptError, StreamingPrompt};
use rig_core::tool::Tool;
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::engine::EventSink;
use crate::message::import_rig_messages;
use crate::persona::Persona;
use crate::prompt::PromptEvent;
use crate::round::{AgentFactory, RoundLedger, RoundState};
use crate::usage::TokenUsage;

/// Shared, prompt-lifetime environment carried by [`CmdTool`].
/// Used to apply campaign commands and record results into the ledger and stream.
#[derive(Clone)]
pub struct CmdToolEnv {
    worker_id: Option<WorkerId>,
    sink: EventSink,
    state: RoundState,
    ledger: RoundLedger,
}

#[derive(Debug, thiserror::Error, Serialize)]
#[error("{error}")]
pub struct CmdFailure<E> {
    /// Unique command identifier string
    command_id: String,
    /// Command error type
    error: E,
}

/// Adapter that exposes a campaign [`Command`] as a `rig` tool.
///
/// Commands are added to personas with [`Persona::with_cmd`](crate::persona::Persona::with_cmd).
pub struct CmdTool<T> {
    inner: T,
    env: CmdToolEnv,
}

impl<T> CmdTool<T> {
    /// Wrap a command as a tool.
    pub fn new(cmd: T, env: &CmdToolEnv) -> Self {
        Self {
            inner: cmd,
            env: env.clone(),
        }
    }
}

impl<T: Command> Tool for CmdTool<T> {
    const NAME: &'static str = T::CMD_NAME;

    type Output = String;
    type Error = T::Error;
    type Args = T::Args;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        self.inner.parameters().into()
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let (result, record) =
            self.env
                .state
                .invoke_command(&self.inner, args, self.env.worker_id.clone());

        self.env.ledger.record_command(record.clone());
        self.env.sink.command(record.clone());

        result.map(|output| {
            let mut doc = Document::new();
            doc.section(format!("{0} {1}", &record.icon, &record.summary), |doc| {
                doc.print(&output);
            });
            doc.render_markdown(0)
        })
    }
}

/// Shared, round-lifetime environment used to create new
/// worker agents, as well as record and stream events.
#[derive(Clone)]
pub struct AgentToolEnv {
    pub worker_id: Option<WorkerId>,
    pub sink: EventSink,
    pub factory: AgentFactory,
    pub ledger: RoundLedger,
}

impl AgentToolEnv {
    pub fn cmd_env(&self) -> CmdToolEnv {
        CmdToolEnv {
            worker_id: self.worker_id.clone(),
            sink: self.sink.clone(),
            state: self.factory.state().clone(),
            ledger: self.ledger.clone(),
        }
    }

    pub fn child_env(&self, id: &WorkerId) -> Self {
        Self {
            worker_id: Some(id.clone()),
            sink: self.sink.clone(),
            factory: self.factory.clone(),
            ledger: self.ledger.clone(),
        }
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
    env: AgentToolEnv,
    name: &'static str,
    description: &'static str,
}

impl<C: CompletionClient + 'static> WorkerTool<C> {
    /// New worker tool from a persona builder function.
    /// Builds the persona once to capture its name and description.
    pub fn new(persona_builder: fn() -> Persona, client: Arc<C>, env: AgentToolEnv) -> Self {
        let persona = persona_builder();
        Self {
            persona_builder,
            client,
            env,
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
    /// The worker agent prompt failed.
    #[error("{0}")]
    PromptError(#[from] PromptError),
    /// Rendering the context templates of the worker failed.
    #[error("{0}")]
    TeraError(#[from] tera::Error),
    /// The worker agent stream failed before producing a final response.
    /// The master sees this as the tool result, so it can react to the failure.
    #[error("worker agent stream failed: {0}")]
    StreamFailed(String),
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

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        // Parallel tool-call guard: lock a global semaphore before running worker agents.
        // Kept alive until end of tool call.
        // NOTE: This locking approach **does not support nested worker calls** - would deadlock.
        // let _guard = WORKER_LOCK.lock().await;

        let id = WorkerId::new();

        let (agent, outcome_log) = self.env.factory.build_agent(
            self.client.clone(),
            (self.persona_builder)(),
            &self.env.child_env(&id),
        )?;

        if self.env.sink.is_live() {
            self.env.sink.worker_started(
                &id,
                self.env.worker_id.clone().as_ref(),
                self.name(),
                args.title.clone(),
                args.prompt.clone(),
            );

            let mut stream = agent.stream_prompt(args.prompt).await;

            let mut final_text = String::new();
            let mut stream_error = None;
            while let Some(item) = stream.next().await {
                if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
                    final_text = resp.output.clone();
                    self.env
                        .ledger
                        .record_worker_usage(&id, TokenUsage::from(resp.usage));
                    let mut worker_messages =
                        import_rig_messages(resp.messages.clone().unwrap_or_default());
                    outcome_log.stamp_messages(&mut worker_messages);
                    self.env
                        .ledger
                        .record_worker_transcript(&id, worker_messages);
                }
                if let Some(mut event) = crate::prompt::map_to_event(item) {
                    crate::prompt::stamp_prompt_outcomes(&mut event, &outcome_log);
                    // A worker stream error is terminal for the worker.
                    // Remember it: an empty final text must not reach the
                    // master as a silent success.
                    if let PromptEvent::Error { message } = &event {
                        stream_error = Some(message.clone());
                    }
                    self.env.sink.worker_prompt_event(event, &id);
                }
            }

            self.env.sink.worker_ended(&id);

            if let Some(message) = stream_error {
                return Err(WorkerToolError::StreamFailed(message));
            }

            Ok(final_text)
        } else {
            // Non-streaming fallback
            agent
                .prompt(args.prompt)
                .await
                .map_err(WorkerToolError::from)
        }
    }
}
