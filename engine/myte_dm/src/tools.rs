use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use derive_more::Display;
use futures::StreamExt;
use futures::lock::Mutex as AsyncMutex;
use myte_core::command::{self, Command};
use rig_core::agent::MultiTurnStreamItem;
use rig_core::client::CompletionClient;
use rig_core::prelude::{Prompt, PromptError, StreamingPrompt};
use rig_core::tool::{Tool, ToolCallExtensions};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::engine::{EngineEvent, EnginePromptEvent};
use crate::message::import_rig_messages;
use crate::persona::Persona;
use crate::tools::context::ToolContext;

pub mod context;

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

mod serde_string_u64 {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let s: &str = Deserialize::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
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

/// Rig tool representing a callable worker agent.
/// Stores enough context to be able to construct a new agent from a persona at tool call time,
/// so that the context docs are ensured up-to-date. Stale campaign context = bad agent decisions.
pub struct WorkerTool<C: CompletionClient + 'static> {
    persona_builder: fn() -> Persona,
    client: Arc<C>,
}

impl<C: CompletionClient + 'static> WorkerTool<C> {
    pub fn new(persona_builder: fn() -> Persona, client: Arc<C>) -> Self {
        Self {
            persona_builder,
            client,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkerToolArgs {
    /// An user-facing title for this task.
    title: String,
    /// A short punctual instruction set for the worker agent.
    prompt: String,
}

#[derive(Debug, thiserror::Error)]
pub enum WorkerToolError {
    #[error("Missing DM tool context")]
    MissingToolContext,
    #[error("{0}")]
    PromptError(#[from] PromptError),
    #[error("{0}")]
    TeraError(#[from] tera::Error),
}

static WORKER_LOCK: LazyLock<AsyncMutex<()>> = LazyLock::new(|| AsyncMutex::new(()));

impl<C> Tool for WorkerTool<C>
where
    C: CompletionClient + Send + Sync + 'static,
{
    const NAME: &'static str = "worker_tool";

    type Error = WorkerToolError;
    type Args = WorkerToolArgs;
    type Output = String;

    fn name(&self) -> String {
        (self.persona_builder)().name.to_lowercase()
    }

    fn description(&self) -> String {
        let persona = (self.persona_builder)();
        format!(
            "
            Prompt a specialized worker to do tasks for you.

            Name: {name}
            Description: {description}
            ",
            name = persona.name,
            description = persona.description,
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
        // Parallel tool-call guard: lock a global semaphore before running worker agents.
        // Kept alive until end of tool call.
        // let _guard = WORKER_LOCK.lock().await;

        let id = WorkerId::new();

        let tool_cx: &ToolContext = extensions
            .get()
            .ok_or(WorkerToolError::MissingToolContext)?;

        let parent_id = tool_cx.current_worker_id();

        let mut worker_extensions = ToolCallExtensions::new();
        worker_extensions.insert(tool_cx.clone().with_worker_id(id));

        let agent = tool_cx.build_agent(self.client.clone(), self.persona_builder)?;

        if let Some(tx) = tool_cx.get_event_tx() {
            tx.unbounded_send(
                EngineEvent::WorkerStart {
                    id,
                    parent_id,
                    name: self.name(),
                    title: args.title.clone(),
                    prompt: args.prompt.clone(),
                }
                .into(),
            )
            .ok();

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
            agent
                .prompt(args.prompt)
                .tool_extensions(extensions.clone())
                .await
                .map_err(WorkerToolError::from)
        }
    }
}
