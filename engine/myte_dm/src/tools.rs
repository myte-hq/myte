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
use crate::session::{GameMode, SessionOp};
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

/// Shared, round-lifetime environment carried by the session tools
/// ([`CheckpointTool`], [`ChoicesTool`]). Used to set the session op of the round.
/// Only master personas get session tools, see
/// [`Persona::session_tools`](crate::persona::Persona::session_tools).
#[derive(Clone)]
pub struct SessionToolEnv {
    state: RoundState,
}

impl SessionToolEnv {
    pub(crate) fn new(state: RoundState) -> Self {
        Self { state }
    }
}

/// Tool result text of a session tool, which tells the agent what it set,
/// and when it replaced its earlier op.
fn set_op_result(name: &str, replaced: bool) -> String {
    if replaced {
        format!("{name} set. It replaced your earlier session op.")
    } else {
        format!("{name} set.")
    }
}

const SESSION_TOOLS_NOTE: &str = "One session op per round: this replaces an op you set earlier in the round. The op applies only when the round completes: a failed round drops it, and you can set it again in the recovery round.";

/// Args of [`CheckpointTool`], written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CheckpointToolArgs {
    /// The one message that crosses into the child checkpoint. It is the input of the
    /// child's first round. Write it as the opening line of the next chapter, and keep it
    /// to one message: everything else from this chat stays behind.
    pub stamp: String,
    /// The game mode of the child checkpoint: "edit" or "play". Omit it to keep the
    /// current mode.
    pub game_mode: Option<GameMode>,
}

/// Session tool that sets [`SessionOp::Checkpoint`]: close the current checkpoint
/// and open its child, stamped with the given message.
pub struct CheckpointTool {
    env: SessionToolEnv,
}

impl CheckpointTool {
    /// New checkpoint tool on the given session state.
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for CheckpointTool {
    const NAME: &'static str = "open_checkpoint";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = CheckpointToolArgs;

    fn description(&self) -> String {
        format!(
            "Close the current checkpoint and open its child checkpoint. The stamp is the one \
             message that crosses: the child starts with an empty chat, and the stamp is the \
             input of its first round. Set game_mode to switch between edit and play, or omit \
             it to keep the current mode. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        json!(schema_for!(CheckpointToolArgs))
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let stamp = args.stamp.trim();
        if stamp.is_empty() {
            return Err(ToolExecutionError::invalid_args(
                "the stamp is empty: write the opening line of the new checkpoint",
            ));
        }
        let replaced = self.env.state.set_op(SessionOp::Checkpoint {
            stamp: stamp.to_string(),
            game_mode: args.game_mode,
        });
        Ok(set_op_result("Checkpoint", replaced.is_some()))
    }
}

/// Args of [`ChoicesTool`], written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChoicesToolArgs {
    /// The choice strings the user picks from. At least one, each non-empty.
    pub choices: Vec<String>,
    /// If true, the user may pick more than one choice, or none at all.
    pub multiple_choice: bool,
    /// If false, the text input hides and the user can only pick.
    pub allow_text_input: bool,
}

/// Session tool that sets [`SessionOp::Choices`]: the user answers the final
/// message of the round by picking from the given choices.
pub struct ChoicesTool {
    env: SessionToolEnv,
}

impl ChoicesTool {
    /// New choices tool on the given session state.
    pub fn new(env: &SessionToolEnv) -> Self {
        Self { env: env.clone() }
    }
}

impl Tool for ChoicesTool {
    const NAME: &'static str = "offer_choices";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = ChoicesToolArgs;

    fn description(&self) -> String {
        format!(
            "End your answer with a list of choices instead of free text. After your final \
             message, the user answers by picking. With multiple_choice set, several picks are \
             allowed, and no pick at all. With allow_text_input set to false, the text input \
             hides and only a pick counts. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        json!(schema_for!(ChoicesToolArgs))
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let choices: Vec<String> = args
            .choices
            .iter()
            .map(|choice| choice.trim().to_string())
            .collect();
        if choices.is_empty() {
            return Err(ToolExecutionError::invalid_args(
                "the choice list is empty: give at least one choice",
            ));
        }
        if choices.iter().any(|choice| choice.is_empty()) {
            return Err(ToolExecutionError::invalid_args(
                "a choice string is empty: write every choice",
            ));
        }
        let replaced = self.env.state.set_op(SessionOp::Choices {
            choices,
            multiple_choice: args.multiple_choice,
            allow_text_input: args.allow_text_input,
        });
        Ok(set_op_result("Choices", replaced.is_some()))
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

    pub fn session_env(&self) -> SessionToolEnv {
        SessionToolEnv::new(self.factory.state().clone())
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

#[cfg(test)]
mod session_tool_tests {
    use myte_core::campaign::Campaign;
    use rig::tool::ToolContext;

    use super::*;
    use crate::session::GameMode;

    fn bench() -> (RoundState, SessionToolEnv) {
        let state = RoundState::new(Campaign::default());
        let env = SessionToolEnv::new(state.clone());
        (state, env)
    }

    fn call_args<T: Tool>(tool: &T, args: T::Args) -> Result<T::Output, T::Error> {
        futures::executor::block_on(tool.call(&mut ToolContext::default(), args))
    }

    #[test]
    fn a_checkpoint_call_sets_the_op() {
        let (state, env) = bench();
        let tool = CheckpointTool::new(&env);

        let result = call_args(
            &tool,
            CheckpointToolArgs {
                stamp: " The party reaches the gate. ".to_string(),
                game_mode: Some(GameMode::Play),
            },
        );

        assert_eq!(result.unwrap(), "Checkpoint set.");
        let Some(SessionOp::Checkpoint { stamp, game_mode }) = state.take_op() else {
            panic!("expected a checkpoint op");
        };
        assert_eq!(stamp, "The party reaches the gate.");
        assert!(matches!(game_mode, Some(GameMode::Play)));
        assert!(state.take_op().is_none());
    }

    #[test]
    fn a_second_op_replaces_the_first_and_says_so() {
        let (state, env) = bench();
        let first = call_args(
            &ChoicesTool::new(&env),
            ChoicesToolArgs {
                choices: vec!["A".to_string()],
                multiple_choice: false,
                allow_text_input: true,
            },
        )
        .unwrap();
        let second = call_args(
            &CheckpointTool::new(&env),
            CheckpointToolArgs {
                stamp: "The party reaches the gate.".to_string(),
                game_mode: None,
            },
        )
        .unwrap();

        assert_eq!(first, "Choices set.");
        assert_eq!(
            second,
            "Checkpoint set. It replaced your earlier session op."
        );
        assert!(matches!(
            state.take_op(),
            Some(SessionOp::Checkpoint { .. })
        ));
    }

    #[test]
    fn an_empty_stamp_is_rejected() {
        let (state, env) = bench();
        let result = call_args(
            &CheckpointTool::new(&env),
            CheckpointToolArgs {
                stamp: "   ".to_string(),
                game_mode: None,
            },
        );

        assert!(result.is_err());
        assert!(state.take_op().is_none());
    }

    #[test]
    fn empty_choice_args_are_rejected() {
        let (state, env) = bench();
        let tool = ChoicesTool::new(&env);
        for choices in [vec![], vec!["A".to_string(), " ".to_string()]] {
            let result = call_args(
                &tool,
                ChoicesToolArgs {
                    choices,
                    multiple_choice: false,
                    allow_text_input: false,
                },
            );
            assert!(result.is_err());
        }
        assert!(state.take_op().is_none());
    }

    #[test]
    fn a_choices_call_keeps_the_flags() {
        let (state, env) = bench();
        let result = call_args(
            &ChoicesTool::new(&env),
            ChoicesToolArgs {
                choices: vec!["Stay".to_string(), " Leave ".to_string()],
                multiple_choice: true,
                allow_text_input: false,
            },
        );

        assert_eq!(result.unwrap(), "Choices set.");
        let Some(SessionOp::Choices {
            choices,
            multiple_choice,
            allow_text_input,
        }) = state.take_op()
        else {
            panic!("expected a choices op");
        };
        assert_eq!(choices, ["Stay", "Leave"]);
        assert!(multiple_choice);
        assert!(!allow_text_input);
    }
}
