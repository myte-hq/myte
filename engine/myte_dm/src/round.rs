//! Round-shared state. [`RoundState`] is what the tools of all agents change,
//! [`RoundLedger`] is what they record. Both feed the [`PromptOutput`](crate::prompt::PromptOutput).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{Arc, Mutex};

use myte_core::Campaign;
use myte_core::campaign::clock::{Clock, TimeSpan};
use myte_core::command::Command;
use myte_core::sight::Viewer;
use myte_core::document::Print;
use myte_core::icons;
use rig::ErrorReport;
use rig::agent::{AgentHook, HookContext, OutcomeAction, OutcomeEvent};
use rig::completion::ToolDefinition;
use rig::effect::{EffectKind, Outcome};
use rig::message::{CallId, ToolName, UserContent as RigUserContent};
use rig::prelude::{Agent, AgentBuilder};
use rig::tool::RegisteredTool;
use rig::tool::server::ToolServer;
use rig::transcript::tool_result_output;
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::config::{Config, Thinking};
use crate::event::{CallBook, EventSink, PromptEvent};
use crate::extra::ExtraContext;
use crate::fold::TranscriptFold;
use crate::message::{Message, Target, ToolResult};
use crate::persona::{Persona, Role};
use crate::provider::ProviderClient;
use crate::session::{Proposal, SessionOp};
use crate::table::TableView;
use crate::templating;
use crate::tools::{AgentToolEnv, WorkerId, worker_tool};
use crate::usage::TokenUsage;

/// The campaign and the session op of a round, changed by the tools of all agents.
#[derive(Debug, Clone)]
pub struct RoundState(Arc<Mutex<StateInner>>);

#[derive(Debug)]
struct StateInner {
    /// The session op set by the master agent. The last op set wins.
    session_op: Option<SessionOp>,
    campaign: Campaign,
    mutated: bool,
    table: Option<TableView>,
    play: PlayFacts,
    /// The clock at the start of the round.
    start_clock: Option<Clock>,
}

/// The play facts of a round. The harness sets them once, at the start of the round.
/// Edit and debug rounds have the default: omniscient lookups.
#[derive(Debug, Clone, Default)]
pub struct PlayFacts {
    /// The viewer of the lookup commands of all agents of the round, see
    /// [`Persona::with_lookups`](crate::persona::Persona::with_lookups).
    pub lookup: Viewer,
    /// The confirmed action of a resolve phase.
    pub proposal: Option<Proposal>,
    /// True for a dungeon master round, which must end with
    /// [`SessionOp::EndTurn`]. See [turns](crate::session#turns).
    pub requires_end_turn: bool,
    /// The in-world time of the confirmed action, from the campaign at the start of the round.
    pub action_time: TimeSpan,
}

impl RoundState {
    pub fn new(campaign: Campaign) -> Self {
        Self::with_table(campaign, None, PlayFacts::default())
    }

    pub fn with_table(campaign: Campaign, table: Option<TableView>, play: PlayFacts) -> Self {
        Self(Arc::new(Mutex::new(StateInner {
            session_op: None,
            start_clock: campaign.clock.clone(),
            campaign,
            mutated: false,
            table,
            play,
        })))
    }

    /// The table view of the round, in any mode. `None` when the backend sends none.
    pub fn table(&self) -> Option<TableView> {
        self.0.lock().unwrap().table.clone()
    }

    /// The play facts of the round.
    pub fn play(&self) -> PlayFacts {
        self.0.lock().unwrap().play.clone()
    }

    /// The seconds that the clock moved forward in this round, by any command.
    pub fn clock_advance(&self) -> u64 {
        let inner = self.0.lock().unwrap();
        match (&inner.campaign.clock, &inner.start_clock) {
            (Some(now), Some(start)) => now.seconds_since(start).max(0) as u64,
            _ => 0,
        }
    }

    /// Invoke a command, potentially modifying the stored campaign.
    /// Builds and returns a [`CommandRecord`] along with the command result.
    /// The command output may borrow the working campaign, so `render` turns it
    /// into an owned value before the working campaign is committed or dropped.
    pub fn invoke_command<T: Command, R>(
        &self,
        cmd: &T,
        args: T::Args,
        worker_id: Option<WorkerId>,
        render: impl for<'c> FnOnce(&T::Output<'c>, &CommandRecord) -> R,
    ) -> (Result<R, T::Error>, CommandRecord) {
        // The command runs under the lock, so two tools that run at once never commit
        // over each other. A failed command leaves the shared campaign untouched.
        let mut inner = self.0.lock().unwrap();
        let mut work = inner.campaign.clone();

        let cmd_id = nanoid::nanoid!();
        let icon = cmd.icon().to_string();
        let summary = cmd.summary(&args, &work);

        let result = cmd.invoke(args, &mut work);
        let mutated = result.is_ok() && T::MUTATES;

        let record = CommandRecord::new(
            worker_id,
            cmd_id,
            T::CMD_NAME.to_string(),
            icon,
            summary,
            &result,
            mutated,
        );
        let result = result.map(|output| render(&output, &record));

        if mutated {
            inner.campaign = work;
            inner.mutated = true;
        }

        (result, record)
    }

    /// Lock the shared campaign and run a function that borrows it.
    pub fn with_campaign<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&Campaign) -> T,
    {
        f(&self.0.lock().unwrap().campaign)
    }

    /// Set the session op of the round. One op per round, the last one wins:
    /// the op set before is returned, so a session tool can tell the agent.
    pub fn set_op(&self, op: SessionOp) -> Option<SessionOp> {
        self.0.lock().unwrap().session_op.replace(op)
    }

    /// The session op of the round so far.
    pub fn peek_op(&self) -> Option<SessionOp> {
        self.0.lock().unwrap().session_op.clone()
    }

    /// Take the session op of the round, leaving the slot empty.
    pub fn take_op(&self) -> Option<SessionOp> {
        self.0.lock().unwrap().session_op.take()
    }

    /// Return a clone of the stored campaign if any command mutated it; `None` otherwise.
    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        let inner = self.0.lock().unwrap();
        inner.mutated.then(|| inner.campaign.clone())
    }
}

/// Records the commands of all agents, and the transcripts and usage of worker agents.
/// Also records the [`RoundStep`]s of all agents in one list, so the list holds their true order.
///
/// A worker that streams has an open fold here. The fold lives in the ledger, not on the stack
/// of the worker future, so it survives when the future is dropped. When the worker ends, its
/// final response is the transcript. A worker that ends with no final response leaves its fold.
///
/// The ledger also keeps the settled tool results of each agent, see [`SettledResults`].
#[derive(Debug, Clone, Default)]
pub struct RoundLedger(Arc<Mutex<LedgerInner>>);

#[derive(Debug, Default)]
struct LedgerInner {
    commands: Vec<CommandRecord>,
    steps: Vec<RoundStep>,
    /// Transcripts of workers that ended.
    workers: HashMap<WorkerId, Vec<Message>>,
    /// Token usage of workers that ended.
    worker_usage: HashMap<WorkerId, TokenUsage>,
    /// Folds of workers that started and did not end yet.
    open: HashMap<WorkerId, TranscriptFold>,
    /// Results of the tool calls that resolved, per agent (master keyed `None`),
    /// in the order they resolved.
    settled: HashMap<Option<WorkerId>, Vec<ToolResult>>,
    /// The rendered context of each agent that was built, master keyed `None`.
    contexts: HashMap<Option<WorkerId>, AgentContext>,
}

impl LedgerInner {
    fn close_worker(&mut self, worker_id: &WorkerId) {
        let Some(fold) = self.open.remove(worker_id) else {
            return;
        };
        self.steps.push(RoundStep::WorkerEnd {
            worker_id: worker_id.clone(),
        });
        let settled = self
            .settled
            .remove(&Some(worker_id.clone()))
            .unwrap_or_default();
        if self.workers.contains_key(worker_id) {
            return;
        }
        let (messages, usage) = fold.finish(settled);
        self.record_worker_end(worker_id, messages, usage);
    }

    fn record_worker_end(
        &mut self,
        worker_id: &WorkerId,
        messages: Vec<Message>,
        usage: TokenUsage,
    ) {
        self.workers.insert(worker_id.clone(), messages);
        self.worker_usage.insert(worker_id.clone(), usage);
    }
}

impl RoundLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep the result of a tool call of an agent the moment the call resolves.
    pub fn settle_call(&self, worker_id: Option<&WorkerId>, result: ToolResult) {
        self.0
            .lock()
            .unwrap()
            .settled
            .entry(worker_id.cloned())
            .or_default()
            .push(result);
    }

    /// Take the settled tool results of an agent. See [`TranscriptFold::finish`].
    pub fn take_settled(&self, worker_id: Option<&WorkerId>) -> Vec<ToolResult> {
        self.0
            .lock()
            .unwrap()
            .settled
            .remove(&worker_id.cloned())
            .unwrap_or_default()
    }

    /// Open a fold for a worker that starts to stream. `prompt` is its first message.
    /// `emit` runs under the lock of the ledger, see [`RoundLedger::record_command`].
    pub fn open_worker(&self, worker_id: &WorkerId, prompt: &str, emit: impl FnOnce()) {
        let mut inner = self.0.lock().unwrap();
        inner.open.insert(
            worker_id.clone(),
            TranscriptFold::new(Message::user_text(prompt)),
        );
        inner.steps.push(RoundStep::WorkerStart {
            worker_id: worker_id.clone(),
        });
        emit();
    }

    /// Fold one stream event of an open worker.
    pub fn feed_worker(&self, worker_id: &WorkerId, event: &PromptEvent) {
        if let Some(fold) = self.0.lock().unwrap().open.get_mut(worker_id) {
            fold.feed(event);
        }
    }

    /// End a worker run. When the worker recorded no transcript, it died before its
    /// final response, and its fold becomes its transcript and usage.
    /// `emit` runs under the lock of the ledger, see [`RoundLedger::record_command`].
    pub fn close_worker(&self, worker_id: &WorkerId, emit: impl FnOnce()) {
        let mut inner = self.0.lock().unwrap();
        inner.close_worker(worker_id);
        emit();
    }

    /// End every worker run that is still open, as [`RoundLedger::close_worker`] does.
    /// Returns the ids of the closed workers.
    pub fn close_open_workers(&self) -> Vec<WorkerId> {
        let mut inner = self.0.lock().unwrap();
        let ids: Vec<WorkerId> = inner.open.keys().cloned().collect();
        for id in &ids {
            inner.close_worker(id);
        }
        ids
    }

    /// Record a command that ended. `emit` runs under the lock of the ledger: when each
    /// step sends its event in `emit`, the events arrive in the order of [`Self::get_steps`].
    pub fn record_command(&self, cmd: CommandRecord, emit: impl FnOnce()) {
        let mut inner = self.0.lock().unwrap();
        inner.steps.push(RoundStep::Command {
            cmd_id: cmd.cmd_id.clone(),
        });
        inner.commands.push(cmd);
        emit();
    }

    /// Record the transcript and usage of a worker from its final response.
    /// The transcript must carry correlation keys, see [`import_rig_messages`](crate::message::import_rig_messages).
    pub fn record_worker_end(
        &self,
        worker_id: &WorkerId,
        messages: Vec<Message>,
        usage: TokenUsage,
    ) {
        self.0
            .lock()
            .unwrap()
            .record_worker_end(worker_id, messages, usage);
    }

    pub fn get_command_log(&self) -> Vec<CommandRecord> {
        self.0.lock().unwrap().commands.clone()
    }

    /// Whether a command of `worker_id` changed the campaign. Commands of the agents
    /// that the worker delegates to do not count.
    pub fn worker_mutated(&self, worker_id: &WorkerId) -> bool {
        self.0
            .lock()
            .unwrap()
            .commands
            .iter()
            .any(|cmd| cmd.mutated && cmd.worker_id.as_ref() == Some(worker_id))
    }

    pub fn get_steps(&self) -> Vec<RoundStep> {
        self.0.lock().unwrap().steps.clone()
    }

    pub fn get_worker_transcripts(&self) -> HashMap<WorkerId, Vec<Message>> {
        self.0.lock().unwrap().workers.clone()
    }

    pub fn get_worker_usage(&self) -> HashMap<WorkerId, TokenUsage> {
        self.0.lock().unwrap().worker_usage.clone()
    }

    /// Keep the rendered context of an agent the moment the agent is built.
    pub fn record_context(&self, worker_id: Option<&WorkerId>, context: AgentContext) {
        self.0
            .lock()
            .unwrap()
            .contexts
            .insert(worker_id.cloned(), context);
    }

    pub fn get_master_context(&self) -> Option<AgentContext> {
        self.0.lock().unwrap().contexts.get(&None).cloned()
    }

    pub fn get_worker_contexts(&self) -> HashMap<WorkerId, AgentContext> {
        self.0
            .lock()
            .unwrap()
            .contexts
            .iter()
            .filter_map(|(id, context)| Some((id.clone()?, context.clone())))
            .collect()
    }
}

/// Agent hook that keeps the result of each tool call in the ledger the moment the call resolves.
///
/// `rig` yields the tool results of a turn only after every call of the turn resolves. When the
/// run dies before that, the results of the calls that did resolve never reach the stream, but
/// their effects (campaign commands, worker runs) already apply. The settled results let the
/// fold answer these calls with what really happened, see [`TranscriptFold::finish`].
///
/// The hook also sends the result to the stream at once, so clients do not wait for the
/// batch. A worker result also goes into the open fold of the worker, since the worker
/// loop that feeds the fold waits for the batch too. The master fold sees the event in
/// the merged stream. The [`CallBook`] makes sure that each call has one `ToolResult` event.
pub struct SettledResults {
    pub(crate) worker_id: Option<WorkerId>,
    pub(crate) ledger: RoundLedger,
    pub(crate) sink: EventSink,
    pub(crate) calls: CallBook,
}

impl SettledResults {
    fn settle(&self, result: ToolResult) {
        if let Some(key) = self.calls.send(&result.id) {
            let event = PromptEvent::ToolResult {
                tool_result: ToolResult {
                    internal_call_id: key.clone(),
                    ..result.clone()
                },
                internal_call_id: key,
            };
            if let Some(worker_id) = &self.worker_id {
                self.ledger.feed_worker(worker_id, &event);
            }
            self.sink.prompt_event(event, self.worker_id.as_ref());
        }
        self.ledger.settle_call(self.worker_id.as_ref(), result);
    }
}

impl AgentHook for SettledResults {
    async fn on_outcome(&self, _ctx: &HookContext, event: OutcomeEvent<'_>) -> OutcomeAction {
        if let Some(result) = settled_result(event.kind, event.call_id, event.outcome) {
            self.settle(result);
        }
        OutcomeAction::Proceed
    }
}

/// The tool result that the model will read for a resolved tool call. `rig` builds the
/// content with the same function when the batch of the call resolves.
fn settled_result(
    kind: &EffectKind,
    call_id: Option<&CallId>,
    outcome: &Result<Outcome, ErrorReport>,
) -> Option<ToolResult> {
    let (EffectKind::ToolCall { name, .. }, Some(call_id), Ok(Outcome::ToolResult { result })) =
        (kind, call_id, outcome)
    else {
        return None;
    };
    let name = ToolName::new(name.clone()).ok()?;
    match tool_result_output(call_id.clone(), name, result) {
        RigUserContent::ToolResult(result) => Some(ToolResult::from(result)),
        _ => None,
    }
}

/// Builds the agents of a round. Each agent renders its context when it is built,
/// so a worker that starts mid-round sees the campaign as the round has changed it.
#[derive(Clone)]
pub struct AgentFactory {
    tera: Arc<Tera>,
    /// See [`templating::create_round_context`].
    round_cx: Arc<tera::Context>,
    config: Arc<Config>,
    provider: ProviderClient,
    state: RoundState,
    /// See [`crate::extra`].
    extra: Option<Arc<ExtraContext>>,
}

/// The rendered templates and the tools of one agent, as the agent got them. `rig` sends
/// the preamble as the system prompt, and each doc as a `<file id: static_doc_N>` block in
/// the first user message. The provider sends the tools in its own wire format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct AgentContext {
    /// Display name of the persona.
    pub persona: String,
    pub model_id: String,
    /// The thinking level the agent asked its model for.
    pub thinking: Thinking,
    pub preamble: RenderedDoc,
    /// The context docs, in the order the agent got them.
    pub docs: Vec<RenderedDoc>,
    /// The tool definitions, in the order the agent got them.
    pub tools: Vec<ToolDoc>,
}

/// One tool definition, as `rig` gives it to the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct ToolDoc {
    pub name: String,
    pub description: String,
    /// The JSON schema of the tool arguments.
    pub parameters: serde_json::Value,
}

impl From<ToolDefinition> for ToolDoc {
    fn from(definition: ToolDefinition) -> Self {
        Self {
            name: definition.name.to_string(),
            description: definition.description,
            parameters: definition.parameters,
        }
    }
}

/// One rendered template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct RenderedDoc {
    /// The template name, for example `docs/session.md`.
    pub template: String,
    pub text: String,
}

impl AgentFactory {
    pub fn new(
        tera: Arc<Tera>,
        round_cx: Arc<tera::Context>,
        config: Arc<Config>,
        provider: ProviderClient,
        state: RoundState,
        extra: Option<Arc<ExtraContext>>,
    ) -> Self {
        Self {
            tera,
            round_cx,
            config,
            provider,
            state,
            extra,
        }
    }

    pub fn state(&self) -> &RoundState {
        &self.state
    }

    /// The provider and model that an agent on `model_id` sends its requests to.
    pub fn target(&self, model_id: &str) -> Target {
        Target::of(&self.provider.model(model_id))
    }

    /// The extra context of the round, see [`crate::extra`].
    pub fn extra(&self) -> Option<&Arc<ExtraContext>> {
        self.extra.as_ref()
    }

    /// Render the preamble and context documents of a persona against the current campaign
    /// and the session JSON of the round.
    /// Picks the model id and the thinking level of the persona role from the config.
    fn render_agent_context(&self, persona: &Persona) -> Result<AgentContext, tera::Error> {
        let tera_cx = templating::create_tera_context(&self.round_cx, &self.state);

        let config = &self.config;
        let (model_id, thinking) = match persona.role {
            Role::Master => (&config.master_model_id, config.master_thinking),
            Role::Worker => (&config.worker_model_id, config.worker_thinking),
            Role::Scout => (&config.scout_model_id, config.scout_thinking),
        };
        let model_id = model_id.clone();

        let render = |template: &str| -> Result<RenderedDoc, tera::Error> {
            Ok(RenderedDoc {
                template: template.to_string(),
                text: self.tera.render(template, &tera_cx)?,
            })
        };
        let preamble = render(persona.preamble.as_ref())?;
        let docs = persona
            .docs
            .iter()
            .map(|doc| render(doc.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(AgentContext {
            persona: persona.name.to_string(),
            model_id,
            thinking,
            preamble,
            docs,
            tools: Vec::new(),
        })
    }

    /// Build a ready `rig` agent for this persona, and its rendered context.
    ///
    /// Renders the persona templates against the current campaign in `env`,
    /// then wires up the persona tools plus one worker tool per worker persona.
    /// The context gets the tool definitions from the running tool server.
    /// The ledger of `env` keeps the context. Sending it to the stream is up to the caller.
    pub fn build_agent(
        &self,
        persona: Persona,
        env: &AgentToolEnv,
    ) -> Result<(Agent, AgentContext), tera::Error> {
        let mut agent_cx = self.render_agent_context(&persona)?;

        let cmd_env = env.cmd_env();
        let session_env = env.session_env(persona.name);
        let mut server = ToolServer::new();
        for tool in persona.tools {
            server = server.registered_tool(tool);
        }
        for spec in persona.cmd_specs {
            let tool: RegisteredTool = spec(&cmd_env);
            server = server.registered_tool(tool);
        }
        for spec in persona.session_tools {
            server = server.registered_tool(spec(&session_env));
        }
        for persona_builder in persona.workers {
            server = server.dynamic_tool(worker_tool(persona_builder, env.clone()));
        }
        let tools = server.run();
        agent_cx.tools = (tools.static_tool_defs().into_iter())
            .map(ToolDoc::from)
            .collect();
        env.ledger
            .record_context(env.worker_id.as_ref(), agent_cx.clone());

        let mut builder = AgentBuilder::new(self.provider.model(&agent_cx.model_id))
            .name(persona.name)
            .description(persona.description)
            .preamble(&agent_cx.preamble.text)
            .default_max_turns(persona.max_turns)
            .add_hook(SettledResults {
                worker_id: env.worker_id.clone(),
                ledger: env.ledger.clone(),
                sink: env.sink.clone(),
                calls: env.calls.clone(),
            })
            .tool_server_handle(tools);
        if let Some(reasoning) = agent_cx.thinking.reasoning() {
            builder = builder.reasoning(reasoning);
        }
        let provider_choice = &self.config.provider_choice;
        if let Some(params) = provider_choice.agent_params(&agent_cx.model_id, agent_cx.thinking) {
            builder = builder.additional_params(params);
        }
        let agent = agent_cx
            .docs
            .iter()
            .fold(builder, |builder, doc| builder.context(doc.text.as_str()))
            .build();
        Ok((agent, agent_cx))
    }
}

/// One step of a round, as the [`RoundLedger`] recorded it. The steps of all agents
/// share one list, in the order they happened. Agents that run at the same time interleave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoundStep {
    /// A worker started. Its parent agent called it a moment before.
    WorkerStart { worker_id: WorkerId },
    /// A command ended. `cmd_id` points into the command log.
    Command { cmd_id: String },
    /// A worker ended.
    WorkerEnd { worker_id: WorkerId },
}

/// A user-facing record of one command run by an agent.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct CommandRecord {
    /// The worker that ran the command. `None` marks the master agent.
    pub worker_id: Option<WorkerId>,
    pub cmd_id: String,
    /// Command name, snake_case
    pub name: String,
    pub icon: String,
    /// Short description of command intent
    pub summary: String,
    pub success: bool,
    /// True when the command changed the campaign.
    pub mutated: bool,
    /// Rendered markdown of the output document, or the error text on failure.
    pub message: String,
}

impl CommandRecord {
    pub fn new<O, E>(
        worker_id: Option<WorkerId>,
        cmd_id: String,
        name: String,
        icon: String,
        summary: String,
        result: &Result<O, E>,
        mutated: bool,
    ) -> Self
    where
        O: Print,
        E: Display,
    {
        let icon = match result {
            Ok(_) => icon,
            Err(_) => format!("{}{icon}", icons::failure()),
        };
        Self {
            worker_id,
            cmd_id,
            name,
            icon,
            summary,
            success: result.is_ok(),
            mutated,
            message: match &result {
                Ok(output) => output.to_markdown(),
                Err(error) => error.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod state_tests {
    use myte_core::campaign::rule::HouseRule;
    use myte_core::crud::Create;

    use super::*;

    /// Tools run at once, so each command must commit on top of the commands before it.
    #[test]
    fn commands_that_run_at_once_all_commit() {
        let state = RoundState::new(Campaign::default());
        let create = HouseRule::build_create_command();
        std::thread::scope(|scope| {
            for i in 0..8 {
                let (state, create) = (&state, &create);
                scope.spawn(move || {
                    let args = serde_json::from_value(serde_json::json!({
                        "name": { "base": format!("Rule {i}"), "alts": [] },
                        "instructions": "Keep it short.",
                    }))
                    .unwrap();
                    let (result, _) = state.invoke_command(create, args, None, |_, _| ());
                    result.unwrap();
                });
            }
        });
        let campaign = state.take_campaign_if_modified().unwrap();
        assert_eq!(campaign.rules.iter().count(), 8);
    }

    #[test]
    fn events_sent_in_emit_arrive_in_the_order_of_the_steps() {
        let ledger = RoundLedger::new();
        let sent = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..4 {
                let (ledger, sent) = (&ledger, &sent);
                scope.spawn(move || {
                    let id = WorkerId::new();
                    let send = |step: RoundStep| sent.lock().unwrap().push(step);
                    ledger.open_worker(&id, "go", || {
                        send(RoundStep::WorkerStart {
                            worker_id: id.clone(),
                        })
                    });
                    for _ in 0..3 {
                        let cmd_id = nanoid::nanoid!();
                        let record = CommandRecord {
                            worker_id: Some(id.clone()),
                            cmd_id: cmd_id.clone(),
                            name: "look".to_string(),
                            icon: "i".to_string(),
                            summary: "s".to_string(),
                            success: true,
                            mutated: false,
                            message: String::new(),
                        };
                        ledger.record_command(record, || send(RoundStep::Command { cmd_id }));
                    }
                    ledger.close_worker(&id, || {
                        send(RoundStep::WorkerEnd {
                            worker_id: id.clone(),
                        })
                    });
                });
            }
        });
        let steps = ledger.get_steps();
        assert_eq!(steps.len(), 4 * 5);
        assert_eq!(*sent.lock().unwrap(), steps);
    }
}

#[cfg(test)]
mod settled_tests {
    use rig::tool::{ToolExecutionError, ToolOutput, ToolResult as RigToolResult};

    use super::*;
    use crate::message::{AssistantContent, ToolCall, ToolFunction, UserContent};
    use crate::test_util::text_of;

    fn tool_call(name: &str) -> EffectKind {
        EffectKind::ToolCall {
            name: name.to_string(),
            args: "{}".to_string(),
        }
    }

    #[test]
    fn a_tool_outcome_settles_as_the_result_the_model_reads() {
        let call_id = CallId::from_wire("call_1");
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::success(ToolOutput::text("title set")),
        });

        let result = settled_result(&tool_call("set_campaign_title"), Some(&call_id), &outcome)
            .expect("a tool outcome settles");
        assert_eq!(result.id, "call_1");
        assert_eq!(result.name, "set_campaign_title");
        assert!(!result.is_error);
        assert_eq!(text_of(&result), "title set");
    }

    #[test]
    fn a_failed_tool_settles_as_an_error_result() {
        let call_id = CallId::from_wire("call_1");
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::failed(ToolExecutionError::other("no such campaign")),
        });

        let result = settled_result(&tool_call("set_campaign_title"), Some(&call_id), &outcome)
            .expect("a failed tool settles");
        assert!(result.is_error);
    }

    #[test]
    fn an_outcome_with_no_call_settles_nothing() {
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::success(ToolOutput::text("ok")),
        });
        assert!(settled_result(&tool_call("scout"), None, &outcome).is_none());
    }

    #[test]
    fn settled_results_stay_per_agent() {
        let ledger = RoundLedger::new();
        let worker = WorkerId::new();
        let call_id = CallId::from_wire("call_1");
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::success(ToolOutput::text("ok")),
        });
        let result = settled_result(&tool_call("scout"), Some(&call_id), &outcome).unwrap();
        ledger.settle_call(Some(&worker), result);

        assert!(ledger.take_settled(None).is_empty());
        assert_eq!(ledger.take_settled(Some(&worker)).len(), 1);
        assert!(ledger.take_settled(Some(&worker)).is_empty());
    }

    fn hook(
        worker_id: Option<WorkerId>,
        ledger: &RoundLedger,
        calls: &CallBook,
    ) -> (
        SettledResults,
        futures::channel::mpsc::UnboundedReceiver<crate::event::StreamEvent>,
    ) {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        let hook = SettledResults {
            worker_id,
            ledger: ledger.clone(),
            sink: EventSink::from_sender(tx),
            calls: calls.clone(),
        };
        (hook, rx)
    }

    fn resolved(call_id: &str, text: &str) -> ToolResult {
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::success(ToolOutput::text(text)),
        });
        settled_result(
            &tool_call("edit_brief"),
            Some(&CallId::from_wire(call_id)),
            &outcome,
        )
        .unwrap()
    }

    #[test]
    fn a_resolved_master_call_is_sent_at_once() {
        let ledger = RoundLedger::new();
        let calls = CallBook::default();
        calls.record("call_1", "k1");
        let (hook, mut rx) = hook(None, &ledger, &calls);

        hook.settle(resolved("call_1", "brief set"));

        let Ok(crate::event::StreamEvent::Prompt {
            ev:
                PromptEvent::ToolResult {
                    tool_result,
                    internal_call_id,
                },
            worker_id: None,
        }) = rx.try_recv()
        else {
            panic!("expected a master tool result");
        };
        assert_eq!(internal_call_id, "k1");
        assert_eq!(tool_result.internal_call_id, "k1");
        assert_eq!(text_of(&tool_result), "brief set");
        assert_eq!(ledger.take_settled(None).len(), 1);
    }

    #[test]
    fn a_call_with_no_key_is_settled_but_not_sent() {
        let ledger = RoundLedger::new();
        let (hook, mut rx) = hook(None, &ledger, &CallBook::default());

        hook.settle(resolved("call_1", "brief set"));

        assert!(rx.try_recv().is_err());
        assert_eq!(ledger.take_settled(None).len(), 1);
    }

    #[test]
    fn a_resolved_worker_call_goes_into_its_open_fold() {
        let ledger = RoundLedger::new();
        let worker = WorkerId::new();
        ledger.open_worker(&worker, "look up the gate", || {});
        ledger.feed_worker(
            &worker,
            &PromptEvent::ToolCall {
                tool_call: ToolCall {
                    id: "call_1".to_string(),
                    internal_call_id: "k1".to_string(),
                    function: ToolFunction {
                        name: "edit_brief".to_string(),
                        arguments: serde_json::json!({}),
                    },
                    native: None,
                },
                internal_call_id: "k1".to_string(),
            },
        );
        let calls = CallBook::default();
        calls.record("call_1", "k1");
        let (hook, mut rx) = hook(Some(worker.clone()), &ledger, &calls);

        hook.settle(resolved("call_1", "the gate is open"));

        assert!(matches!(rx.try_recv(),
            Ok(crate::event::StreamEvent::Prompt { worker_id: Some(id), .. }) if id == worker));
        ledger.close_worker(&worker, || {});
        let transcript = &ledger.get_worker_transcripts()[&worker];
        let [
            _,
            Message::Assistant { content: calls, .. },
            Message::User { content: answers },
        ] = &transcript[..]
        else {
            panic!("expected input, call and one answer: {transcript:?}");
        };
        let AssistantContent::ToolCall { tool_call } = &calls[0] else {
            panic!("expected a tool call");
        };
        let [UserContent::ToolResult { result }] = &answers[..] else {
            panic!("expected one tool result: {answers:?}");
        };
        assert_eq!(result.internal_call_id, tool_call.internal_call_id);
        assert_eq!(text_of(result), "the gate is open");
    }

    #[test]
    fn a_dead_worker_keeps_its_settled_results() {
        let ledger = RoundLedger::new();
        let worker = WorkerId::new();
        ledger.open_worker(&worker, "look up the gate", || {});
        ledger.feed_worker(
            &worker,
            &PromptEvent::ToolCall {
                tool_call: ToolCall {
                    id: "call_1".to_string(),
                    internal_call_id: "k1".to_string(),
                    function: ToolFunction {
                        name: "read_location".to_string(),
                        arguments: serde_json::json!({}),
                    },
                    native: None,
                },
                internal_call_id: "k1".to_string(),
            },
        );
        let call_id = CallId::from_wire("call_1");
        let outcome = Ok(Outcome::ToolResult {
            result: RigToolResult::success(ToolOutput::text("the gate is open")),
        });
        let result = settled_result(&tool_call("read_location"), Some(&call_id), &outcome).unwrap();
        ledger.settle_call(Some(&worker), result);

        ledger.close_worker(&worker, || {});

        let transcript = &ledger.get_worker_transcripts()[&worker];
        let [
            _,
            Message::Assistant { content: calls, .. },
            Message::User { content: answers },
        ] = &transcript[..]
        else {
            panic!("expected input, call and answer: {transcript:?}");
        };
        assert!(matches!(&calls[0], AssistantContent::ToolCall { .. }));
        let UserContent::ToolResult { result } = &answers[0] else {
            panic!("expected a tool result");
        };
        assert_eq!(text_of(result), "the gate is open");
        assert!(!result.is_error);
    }
}

#[cfg(test)]
mod early_result_tests {
    use std::time::Duration;

    use futures::stream::{self, PollNext};
    use futures::{StreamExt, future};
    use rig::test_utils::{MockCompletionModel, MockStreamEvent, MockToolError};
    use rig::tool::{Tool, ToolContext};
    use serde_json::json;

    use super::*;
    use crate::event::{StreamEvent, StreamMapper};

    #[derive(Deserialize)]
    struct NoArgs {}

    fn no_parameters() -> serde_json::Value {
        json!({ "type": "object", "properties": {} })
    }

    /// Resolves only after the test sees the result of `Fast`.
    struct Slow(Arc<tokio::sync::Notify>);

    impl Tool for Slow {
        const NAME: &'static str = "worldsmith";
        type Error = MockToolError;
        type Args = NoArgs;
        type Output = String;

        fn description(&self) -> String {
            "slow".to_string()
        }

        fn parameters(&self) -> serde_json::Value {
            no_parameters()
        }

        async fn call(&self, _: &mut ToolContext, _: NoArgs) -> Result<String, MockToolError> {
            self.0.notified().await;
            Ok("world built".to_string())
        }
    }

    struct Fast;

    impl Tool for Fast {
        const NAME: &'static str = "edit_brief";
        type Error = MockToolError;
        type Args = NoArgs;
        type Output = String;

        fn description(&self) -> String {
            "fast".to_string()
        }

        fn parameters(&self) -> serde_json::Value {
            no_parameters()
        }

        async fn call(&self, _: &mut ToolContext, _: NoArgs) -> Result<String, MockToolError> {
            Ok("brief set".to_string())
        }
    }

    fn result_of(event: &StreamEvent) -> Option<&ToolResult> {
        match event {
            StreamEvent::Prompt {
                ev: PromptEvent::ToolResult { tool_result, .. },
                worker_id: None,
            } => Some(tool_result),
            _ => None,
        }
    }

    /// A slow call must not hold back the result of a fast call of the same batch.
    /// If the result of `Fast` waited for the batch, `Slow` would never resolve.
    #[tokio::test]
    async fn a_fast_result_does_not_wait_for_a_slow_call() {
        let model = MockCompletionModel::from_stream_turns([
            vec![
                MockStreamEvent::tool_call("tc_slow", "worldsmith", json!({})),
                MockStreamEvent::tool_call("tc_fast", "edit_brief", json!({})),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
            vec![
                MockStreamEvent::text("done"),
                MockStreamEvent::final_response_with_total_tokens(0),
            ],
        ]);
        let gate = Arc::new(tokio::sync::Notify::new());
        let (tx, rx) = futures::channel::mpsc::unbounded();
        let calls = CallBook::default();
        let ledger = RoundLedger::new();
        let agent = AgentBuilder::new(model)
            .tool(Slow(gate.clone()))
            .tool(Fast)
            .add_hook(SettledResults {
                worker_id: None,
                ledger: ledger.clone(),
                sink: EventSink::from_sender(tx),
                calls: calls.clone(),
            })
            .build();

        let mut mapper = StreamMapper::new(calls);
        let master = agent
            .prompt("go")
            .max_turns(3)
            .tool_concurrency(4)
            .stream()
            .filter_map(move |item| {
                future::ready(mapper.map_to_event(item).map(StreamEvent::master_prompt))
            });
        drop(agent);
        let mut merged =
            stream::select_with_strategy(rx, master, |_: &mut ()| PollNext::Left).boxed();

        let mut events = Vec::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(event) = merged.next().await {
                if result_of(&event).is_some_and(|result| result.id == "tc_fast") {
                    gate.notify_one();
                }
                events.push(event);
            }
        })
        .await
        .expect("the fast result must reach the stream before the batch resolves");

        let results: Vec<&ToolResult> = events.iter().filter_map(result_of).collect();
        let ids: Vec<&str> = results.iter().map(|result| result.id.as_str()).collect();
        assert_eq!(ids, ["tc_fast", "tc_slow"]);

        let call_key = |id: &str| {
            events.iter().find_map(|event| match event {
                StreamEvent::Prompt {
                    ev: PromptEvent::ToolCall { tool_call, .. },
                    ..
                } if tool_call.id == id => Some(tool_call.internal_call_id.clone()),
                _ => None,
            })
        };
        for result in results {
            assert_eq!(Some(result.internal_call_id.clone()), call_key(&result.id));
        }
        assert!(events.iter().any(|event| matches!(
            event,
            StreamEvent::Prompt {
                ev: PromptEvent::FinalResponse { .. },
                ..
            }
        )));
    }
}
