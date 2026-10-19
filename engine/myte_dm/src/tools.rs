//! The tools that personas hand to their agents: campaign commands ([`CmdTool`]),
//! session tools ([`CheckpointTool`], [`ChoicesTool`], [`KnifeTool`]) and worker agents
//! ([`worker_tool`]).

use std::sync::Arc;

use derive_more::Display;
use futures::StreamExt;
use myte_core::command::{Command, args_schema};
use myte_core::document::Document;
use rig::agent::MultiTurnStreamItem;
use rig::message::ToolName;
use rig::tool::{DynamicTool, Tool, ToolContext, ToolExecutionError, ToolOutput};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::event::{CallBook, EventSink, PromptEvent, StreamMapper};
use crate::extra::{CutError, ExtraContext};
use crate::message::{import_rig_messages, note_block};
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
    format!(
        "{0} {1} {2}",
        record.icon,
        record.summary,
        cmd_stamp(&record.cmd_id)
    )
}

/// The text before the command ID in a stamp.
const STAMP_MARK: &str = "· ⌁";

/// The mark of a command in its tool result text.
///
/// The timeline joins a command event to its tool-call block by reading this
/// mark back with [`find_cmd_stamp`], so both sides must use these functions.
pub fn cmd_stamp(cmd_id: &str) -> String {
    format!("{STAMP_MARK}{cmd_id}")
}

/// The command ID of the first [`cmd_stamp`] in `text`. `None` when `text` has no stamp.
pub fn find_cmd_stamp(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once(STAMP_MARK)?;
    rest.split_whitespace().next()
}

/// Only master personas get session tools, see
/// [`Persona::session_tools`](crate::persona::Persona::session_tools).
#[derive(Clone)]
pub struct SessionToolEnv {
    state: RoundState,
    /// The extra context of the round, see [`crate::extra`].
    extra: Option<Arc<ExtraContext>>,
    /// The name of the master persona that owns the session tools.
    persona: &'static str,
}

impl SessionToolEnv {
    pub(crate) fn new(
        state: RoundState,
        extra: Option<Arc<ExtraContext>>,
        persona: &'static str,
    ) -> Self {
        Self {
            state,
            extra,
            persona,
        }
    }
}

/// Tool result text of a session tool, which tells the agent what it set,
/// and when it replaced its earlier op.
fn set_op_result(result: &str, replaced: bool) -> String {
    if replaced {
        format!("{result} {REPLACED_NOTE}")
    } else {
        result.to_string()
    }
}

pub(crate) const REPLACED_NOTE: &str = "This op replaced your earlier session op.";

pub(crate) const CHECKPOINT_RESULT: &str = "Checkpoint scheduled. It opens when this round ends. \
     Until then, you are still in the current checkpoint, and the chat does not change. \
     The new checkpoint forgets this chat. \
     If you did not commit a fact of this chat to the campaign yet, commit it now with your workers. \
     Then write your final reply. \
     It becomes the context of the new checkpoint, so write what the new checkpoint must know.";

pub(crate) const CHOICES_RESULT: &str = "Choices scheduled. Now write the question as your final reply. \
     The user sees the choices below it.";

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
    /// The user can replace your instructions with a message of their own before the kickoff starts.
    /// Your final text still goes to the new checkpoint as context.
    pub instructions: Option<String>,
    /// The game mode of the child checkpoint: "edit", "play" or "debug". Omit it to keep the current mode.
    /// A "debug" checkpoint belongs to the Dungeon Doctor: it examines the record of this
    /// checkpoint and heals the campaign. Open one when a round fails, a tool keeps failing,
    /// or the campaign holds damage that you cannot repair. Say what went wrong in your final reply.
    pub game_mode: Option<GameMode>,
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
            "Schedules a new checkpoint in this session. The engine opens it when this round ends, \
             after your final reply. The new checkpoint starts with an empty chat. \
             Only the campaign, your final reply and your instructions reach it. \
             Before you call this tool, commit to the campaign the facts of this chat that you did not commit yet. \
             {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<CheckpointToolArgs>().into()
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
        });
        Ok(set_op_result(CHECKPOINT_RESULT, replaced.is_some()))
    }
}

/// Args of [`ChoicesTool`], written by the calling master agent.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChoicesToolArgs {
    /// The choice strings the user picks from. At least one, each non-empty.
    pub choices: Vec<String>,
    /// If true, the user may pick more than one choice, or none at all.
    pub multiple_choice: bool,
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
            "Schedules a pick list that ends your answer. Call this tool first. \
             Then write the question as prose in your final reply. \
             Do not write the question before the call. \
             With multiple_choice set, the user may pick several choices, or none. \
             The user can also answer with free text. {SESSION_TOOLS_NOTE}"
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<ChoicesToolArgs>().into()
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
        });
        Ok(set_op_result(CHOICES_RESULT, replaced.is_some()))
    }
}

/// The most bytes of numbered lines that one [`KnifeTool`] call returns.
pub const KNIFE_CAP: usize = 40_000;

/// Args of [`KnifeTool`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct KnifeToolArgs {
    /// The first line of the cut, 1-based. Omit it to start at line 1.
    pub from: Option<usize>,
    /// The last line of the cut, inclusive. Omit it to cut to the end.
    pub to: Option<usize>,
    /// Keep only the lines of the range that hold this text, case-insensitive.
    /// Use it to find the lines to cut next.
    pub find: Option<String>,
}

/// Session tool that reads the extra context of the round in slices of numbered lines,
/// see [`crate::extra`]. It sets no session op.
pub struct KnifeTool {
    extra: Option<Arc<ExtraContext>>,
}

impl KnifeTool {
    pub fn new(env: &SessionToolEnv) -> Self {
        Self {
            extra: env.extra.clone(),
        }
    }
}

impl Tool for KnifeTool {
    const NAME: &'static str = "knife";

    type Output = String;
    type Error = ToolExecutionError;
    type Args = KnifeToolArgs;

    fn description(&self) -> String {
        format!(
            "Cuts numbered lines out of the extra context of this round. \
             The extra context is a long text outside your context window. \
             Your docs tell what it holds, and give its outline with the line range of each section. \
             Give `from` and `to` to cut a range. Give `find` to keep only the lines that hold a text. \
             One cut returns at most {KNIFE_CAP} bytes. When the cap stops a cut, the result tells where to go on."
        )
    }

    fn parameters(&self) -> serde_json::Value {
        args_schema::<KnifeToolArgs>().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        let Some(extra) = &self.extra else {
            return Err(ToolExecutionError::other(
                "this round has no extra context: there is nothing to cut",
            ));
        };
        let find = args
            .find
            .as_deref()
            .map(str::trim)
            .filter(|find| !find.is_empty());
        let cut = match find {
            Some(needle) => extra.find(needle, args.from, args.to, KNIFE_CAP),
            None => extra.cut(args.from, args.to, KNIFE_CAP),
        }
        .map_err(|error| match error {
            CutError::Empty => ToolExecutionError::other(error.to_string()),
            _ => ToolExecutionError::invalid_args(error.to_string()),
        })?;

        let lines = extra.len();
        let mut head = match find {
            Some(needle) => format!(
                "{} lines hold \"{needle}\" in lines {}-{} of {lines}.",
                cut.matches, cut.from, cut.to
            ),
            None => format!("Lines {}-{} of {lines}.", cut.from, cut.to),
        };
        if cut.to < cut.end {
            head.push_str(&format!(
                " The cap stopped the cut. To go on, call again with `from` {}.",
                cut.to + 1
            ));
        }
        Ok(format!("{head}\n\n{}", cut.text))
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
        SessionToolEnv::new(
            self.factory.state().clone(),
            self.factory.extra().cloned(),
            persona,
        )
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
