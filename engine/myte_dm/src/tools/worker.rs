use derive_more::Display;
use futures::StreamExt;
use myte_core::command::args_schema;
use rig::agent::MultiTurnStreamItem;
use rig::message::ToolName;
use rig::tool::{DynamicTool, ToolContext, ToolExecutionError, ToolOutput};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::AgentToolEnv;
use crate::event::{PromptEvent, StreamMapper};
use crate::message::{import_rig_messages, note_block};
use crate::persona::{Persona, Role};
use crate::round::RoundLedger;
use crate::usage::TokenUsage;

/// Unique identifier of a single worker agent run.
#[derive(Debug, Display, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(transparent)]
#[ts(type = "string")]
pub struct WorkerId(String);
impl WorkerId {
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

/// A tool that runs a worker agent of `persona_builder`.
///
/// The agent is built at call time, so its context docs show the campaign as it is then.
/// Stale campaign context = bad agent decisions.
///
/// Each worker persona is its own tool, named after the persona. `rig` takes the name of a
/// [`Tool`](rig::tool::Tool) impl from its type, so a worker tool is a [`DynamicTool`] instead.
pub fn worker_tool(persona_builder: fn() -> Persona, env: AgentToolEnv) -> DynamicTool {
    let persona = persona_builder();
    let name = persona.name.to_lowercase();
    let (intro, outro) = match persona.role {
        Role::Scout => (
            "Prompt a fast, read-only scout to look things up for you.",
            "",
        ),
        _ => (
            "Prompt a specialized worker to do tasks for you.",
            "\n\nOnly these commands change the campaign. Ask only for changes that they can make. \
             State the goal and the scope. Do not prescribe the format of the reply.",
        ),
    };
    let cmd_env = env.cmd_env();
    let commands: Vec<String> = persona
        .cmd_specs
        .into_iter()
        .map(|spec| spec(&cmd_env).name())
        .collect();
    let description = format!(
        "{intro}\n\nName: {name}\nDescription: {description}\nCommands: {commands}{outro}",
        description = persona.description,
        commands = commands.join(", "),
    );
    let parameters = args_schema::<WorkerToolArgs>().into();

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

    let persona = persona_builder();
    let role = persona.role;
    let child_env = env.child_env(&id);
    let (agent, context) = env
        .factory
        .build_agent(persona, &child_env)
        .map_err(|error| ToolExecutionError::other(error.to_string()))?;

    if !env.sink.is_live() {
        // A muted sink means a non-streaming `Harness::prompt`: nothing to fold or send.
        let response = agent
            .prompt(args.prompt)
            .await
            .map_err(|error| ToolExecutionError::other(error.to_string()))?;
        return Ok(worker_report(response.output(), role, &env.ledger, &id));
    }

    env.ledger.open_worker(&id, &args.prompt, || {
        env.sink.worker_started(
            &id,
            env.worker_id.as_ref(),
            name,
            args.title.clone(),
            args.prompt.clone(),
        )
    });
    env.sink.agent_context(Some(&id), context);

    let mut final_text = String::new();
    let mut stream_error = None;
    let mut mapper = StreamMapper::new(child_env.calls.clone());
    let mut stream = agent.prompt(args.prompt).stream();

    while let Some(item) = stream.next().await {
        if let Ok(MultiTurnStreamItem::FinalResponse(resp)) = &item {
            final_text = resp.output();
            env.ledger.record_worker_end(
                &id,
                import_rig_messages(resp.messages.clone()),
                TokenUsage::from(resp.usage),
            );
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

    env.ledger.close_worker(&id, || env.sink.worker_ended(&id));

    if let Some(message) = stream_error {
        return Err(ToolExecutionError::other(format!(
            "worker agent stream failed: {message}"
        )));
    }

    Ok(worker_report(final_text, role, &env.ledger, &id))
}

/// The engine note that the master gets when a worker changed nothing in the campaign.
const NO_CHANGE_NOTE: &str = "The worker changed nothing in the campaign. \
    Changes that its reply claims did not happen.";

/// The tool output of a worker run: its final text, and a [`NO_CHANGE_NOTE`] when a
/// worker of [`Role::Worker`] changed nothing.
///
/// A small model can act out a task in text instead of calling its tools. The master
/// cannot tell that reply from a report of real work, so the engine tells it.
fn worker_report(text: String, role: Role, ledger: &RoundLedger, id: &WorkerId) -> ToolOutput {
    if role != Role::Worker || ledger.worker_mutated(id) {
        return ToolOutput::text(text);
    }
    ToolOutput::text(format!("{text}\n\n{}", note_block(NO_CHANGE_NOTE)))
}
