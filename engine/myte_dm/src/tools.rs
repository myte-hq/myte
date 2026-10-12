//! Agent tools for use in personas

use derive_more::Display;
use futures::StreamExt;
use myte_core::command::Command;
use myte_core::document::Document;
use rig::agent::MultiTurnStreamItem;
use rig::message::ToolName;
use rig::tool::{DynamicTool, Tool, ToolContext, ToolExecutionError, ToolOutput};
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::event::{CallBook, EventSink, PromptEvent, StreamMapper};
use crate::message::import_rig_messages;
use crate::persona::{Persona, Role};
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

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let (result, record) = self.env.state.invoke_command(
            &self.inner,
            args,
            self.env.worker_id.clone(),
            |output, record| {
                let mut doc = Document::new();
                doc.section(format!("{0} {1}", record.icon, record.summary), |doc| {
                    doc.print(output);
                });
                doc.render_markdown(0)
            },
        );

        self.env.ledger.record_command(record.clone());
        self.env.sink.command(record);

        result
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
    /// The tool calls of the agent that this env belongs to. Its stream mapper uses them.
    pub calls: CallBook,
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
            calls: CallBook::default(),
        }
    }
}

/// Unique identifier of a single worker agent run.
/// Serialized as a plain string in TypeScript bindings.
#[derive(Debug, Display, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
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

/// Args for the worker tool; written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkerToolArgs {
    /// An user-facing title for this task.
    title: String,
    /// A short punctual instruction set for the worker agent.
    prompt: String,
}

/// Rig tool representing a callable worker agent.
///
/// Stores enough context to be able to construct a new agent from a persona at tool call time,
/// so that the context docs are ensured up-to-date. Stale campaign context = bad agent decisions.
///
/// Worker personas become one tool each, so the tool carries the persona's
/// name; `rig` derives a tool's registration name from its type, so a worker
/// tool is defined at runtime as a [`DynamicTool`] rather than a [`Tool`] impl.
pub fn worker_tool(persona_builder: fn() -> Persona, env: AgentToolEnv) -> DynamicTool {
    let persona = persona_builder();
    let name = persona.name.to_lowercase();
    let intro = match persona.role {
        Role::Scout => "Prompt a fast, read-only scout to look things up for you.",
        _ => "Prompt a specialized worker to do tasks for you.",
    };
    let description = format!(
        "
        {intro}

        Name: {name}
        Description: {description}
        ",
        intro = intro,
        name = name,
        description = persona.description,
    );
    let parameters = json!(schema_for!(WorkerToolArgs));

    DynamicTool::new_with_context(
        ToolName::new(&name).expect("persona names are non-empty"),
        description,
        parameters,
        move |_context: &mut ToolContext, args: serde_json::Value| {
            let env = env.clone();
            let name = name.clone();
            Box::pin(async move {
                let args: WorkerToolArgs = serde_json::from_value(args)
                    .map_err(|error| ToolExecutionError::invalid_args(error.to_string()))?;
                run_worker(persona_builder, env, name, args).await
            })
        },
    )
}

/// Run one worker agent, streaming its events onto the round's sink and
/// returning its final answer as the tool output.
async fn run_worker(
    persona_builder: fn() -> Persona,
    env: AgentToolEnv,
    name: String,
    args: WorkerToolArgs,
) -> Result<ToolOutput, ToolExecutionError> {
    let id = WorkerId::new();

    let child_env = env.child_env(&id);
    let agent = env
        .factory
        .build_agent(persona_builder(), &child_env)
        .map_err(|error| ToolExecutionError::other(error.to_string()))?;

    if !env.sink.is_live() {
        // Non-streaming fallback
        let response = agent
            .prompt(args.prompt)
            .await
            .map_err(|error| ToolExecutionError::other(error.to_string()))?;
        return Ok(ToolOutput::text(response.output()));
    }

    env.sink.worker_started(
        &id,
        env.worker_id.as_ref(),
        name,
        args.title.clone(),
        args.prompt.clone(),
    );
    env.ledger.open_worker(&id, &args.prompt);

    let mut final_text = String::new();
    let mut stream_error = None;
    let mut mapper = StreamMapper::new(child_env.calls.clone());
    let mut stream = agent.prompt(args.prompt).stream();

    while let Some(item) = stream.next().await {
        if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
            final_text = resp.output();
            env.ledger
                .record_worker_usage(&id, TokenUsage::from(resp.usage));
            let worker_messages = import_rig_messages(resp.messages.clone());
            env.ledger.record_worker_transcript(&id, worker_messages);
        }
        if let Some(event) = mapper.map_to_event(item) {
            env.ledger.feed_worker(&id, &event);
            // A worker stream error is terminal for the worker.
            // Remember it: an empty final text must not reach the
            // master as a silent success.
            if let PromptEvent::Error { message, .. } = &event {
                stream_error = Some(message.clone());
            }
            env.sink.worker_prompt_event(event, &id);
        }
    }

    env.ledger.close_worker(&id);
    env.sink.worker_ended(&id);

    if let Some(message) = stream_error {
        return Err(ToolExecutionError::other(format!(
            "worker agent stream failed: {message}"
        )));
    }

    Ok(ToolOutput::text(final_text))
}
