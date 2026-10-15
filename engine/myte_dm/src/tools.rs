//! The tools that personas hand to their agents: campaign commands ([`CmdTool`]),
//! session tools ([`CheckpointTool`], [`ChoicesTool`]) and worker agents ([`worker_tool`]).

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
use crate::round::{AgentFactory, CommandRecord, RoundLedger, RoundState};
use crate::session::{GameMode, SessionOp};
use crate::usage::TokenUsage;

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
    type Error = ToolExecutionError;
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
                doc.section(cmd_result_header(record), |doc| {
                    doc.print(output);
                });
                doc.render_markdown(0)
            },
        );

        let result = result.map_err(|error| {
            let mut doc = Document::new();
            doc.section(cmd_result_header(&record), |doc| {
                doc.paragraph(error.to_string());
            });
            ToolExecutionError::other(error.to_string())
                .with_model_feedback(doc.render_markdown(0))
                .with_source(error)
        });

        let sink = &self.env.sink;
        self.env
            .ledger
            .record_command(record.clone(), || sink.command(record));

        result
    }
}

/// Header of a command tool result, shared by success and failure.
fn cmd_result_header(record: &CommandRecord) -> String {
    format!("{0} {1}", record.icon, record.summary)
}

/// Only master personas get session tools, see
/// [`Persona::session_tools`](crate::persona::Persona::session_tools).
#[derive(Clone)]
pub struct SessionToolEnv {
    state: RoundState,
    /// The name of the master persona that owns the session tools.
    persona: &'static str,
}

impl SessionToolEnv {
    pub(crate) fn new(state: RoundState, persona: &'static str) -> Self {
        Self { state, persona }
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
    /// A short label for the current checkpoint, which this call closes.
    /// Name what happened in this checkpoint in a few words.
    pub stamp: String,
    /// Leading instructions given to the agent in the kickoff prompt of the new checkpoint.
    /// At this point, the agent will have forgotten all of the chat history you can see.
    /// It is usually recommended to ask for a resume of recent session events, or a relevant call to action for the player(s).
    /// You may also instruct the agent to read up on the relevant lore using `search`, `inspect` and `insight` tools.
    pub instructions: Option<String>,
    /// The game mode of the child checkpoint: "edit" or "play". Omit it to keep the current mode.
    pub game_mode: Option<GameMode>,
    /// If true, the user can replace your instructions with a message of their own before the kickoff starts.
    /// Your final text still goes to the new checkpoint as context.
    /// Set it to true when the next chapter is open and the user should steer it: your instructions are a suggestion.
    /// Set it to false when your instructions carry what the new checkpoint must know to stay coherent:
    /// a scene in progress, a pending consequence, or a task the user asked you to finish.
    pub allow_custom_message: bool,
}

/// Session tool that sets [`SessionOp::Checkpoint`]: stamp and close the current
/// checkpoint, and open its child.
pub struct CheckpointTool {
    env: SessionToolEnv,
}

impl CheckpointTool {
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
            "Opens a new checkpoint in this session. This resets chat history and only forwards
             engine-generated context, along with instructions of your choosing, to the new checkpoint's initial kickoff prompt.
             {SESSION_TOOLS_NOTE}"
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
                "the stamp is empty: write a short label for the current checkpoint",
            ));
        }
        let message = args
            .instructions
            .map(|message| message.trim().to_string())
            .filter(|message| !message.is_empty());
        let replaced = self.env.state.set_op(SessionOp::Checkpoint {
            stamp: stamp.to_string(),
            message,
            author: self.env.persona.to_string(),
            game_mode: args.game_mode,
            allow_custom_message: args.allow_custom_message,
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

/// What the tools of one agent share. Each worker gets a child env, see [`AgentToolEnv::child_env`].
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

    pub fn session_env(&self, persona: &'static str) -> SessionToolEnv {
        SessionToolEnv::new(self.factory.state().clone(), persona)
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
/// [`Tool`] impl from its type, so a worker tool is a [`DynamicTool`] instead.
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
    let (agent, context) = env
        .factory
        .build_agent(persona_builder(), &child_env)
        .map_err(|error| ToolExecutionError::other(error.to_string()))?;

    if !env.sink.is_live() {
        // A muted sink means a non-streaming `Harness::prompt`: nothing to fold or send.
        let response = agent
            .prompt(args.prompt)
            .await
            .map_err(|error| ToolExecutionError::other(error.to_string()))?;
        return Ok(ToolOutput::text(response.output()));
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
        let env = SessionToolEnv::new(state.clone(), "Lore Master");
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
                stamp: " At the gate ".to_string(),
                instructions: Some(" Open with the guards. ".to_string()),
                game_mode: Some(GameMode::Play),
                allow_custom_message: true,
            },
        );

        assert_eq!(result.unwrap(), "Checkpoint set.");
        let Some(SessionOp::Checkpoint {
            stamp,
            message,
            author,
            game_mode,
            allow_custom_message,
        }) = state.take_op()
        else {
            panic!("expected a checkpoint op");
        };
        assert_eq!(stamp, "At the gate");
        assert_eq!(message.as_deref(), Some("Open with the guards."));
        assert_eq!(author, "Lore Master");
        assert!(matches!(game_mode, Some(GameMode::Play)));
        assert!(allow_custom_message);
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
                stamp: "At the gate".to_string(),
                instructions: None,
                game_mode: None,
                allow_custom_message: false,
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
                instructions: None,
                game_mode: None,
                allow_custom_message: false,
            },
        );

        assert!(result.is_err());
        assert!(state.take_op().is_none());
    }

    #[test]
    fn a_blank_message_is_no_message() {
        let (state, env) = bench();
        call_args(
            &CheckpointTool::new(&env),
            CheckpointToolArgs {
                stamp: "At the gate".to_string(),
                instructions: Some("  ".to_string()),
                game_mode: None,
                allow_custom_message: false,
            },
        )
        .unwrap();

        assert!(matches!(
            state.take_op(),
            Some(SessionOp::Checkpoint { message: None, .. })
        ));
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

#[cfg(test)]
mod cmd_tool_tests {
    use myte_core::campaign::Campaign;
    use myte_core::metadata::SetMetaField;
    use rig::tool::ToolContext;

    use super::*;
    use crate::event::EventSink;

    #[test]
    fn a_failed_command_shows_its_error_to_the_model() {
        let env = CmdToolEnv {
            worker_id: None,
            sink: EventSink::mute(),
            state: RoundState::new(Campaign::default()),
            ledger: RoundLedger::new(),
        };
        let tool = CmdTool::new(SetMetaField, &env);
        let args = serde_json::from_value(json!({
            "target": { "kind": "character", "id": "abcdef" },
            "key": "anchor_location",
            "value": "Treadwell",
        }))
        .unwrap();

        let error =
            futures::executor::block_on(tool.call(&mut ToolContext::default(), args)).unwrap_err();

        let feedback = error.model_feedback().unwrap();
        assert!(feedback.starts_with("# "), "{feedback}");
        assert!(
            feedback.contains("Set metadata for character"),
            "{feedback}"
        );
        assert!(feedback.contains("Missing"), "{feedback}");
    }
}
