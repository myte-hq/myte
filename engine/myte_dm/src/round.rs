//! Agent-round infrastructure. This is what exposes the game engine to the agent's toolset
//! and collects for the final [`PromptOutput`](crate::prompt::PromptOutput).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::Command;
use myte_core::document::Print;
use rig::ErrorReport;
use rig::agent::{AgentHook, HookContext, OutcomeAction, OutcomeEvent};
use rig::effect::{EffectKind, Outcome};
use rig::message::{CallId, ToolName, UserContent as RigUserContent};
use rig::prelude::{Agent, AgentBuilder};
use rig::tool::RegisteredTool;
use rig::tool::server::ToolServer;
use rig::transcript::tool_result_output;
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::config::Config;
use crate::event::{CallBook, EventSink, PromptEvent};
use crate::fold::TranscriptFold;
use crate::message::{Message, ToolResult, stamp_correlation_keys};
use crate::persona::{Persona, Role};
use crate::provider::ProviderClient;
use crate::session::SessionOp;
use crate::templating;
use crate::tools::{AgentToolEnv, WorkerId, worker_tool};
use crate::usage::TokenUsage;

/// Round-lifetime shared state used to let the agent update campaign state.
#[derive(Debug, Clone)]
pub struct RoundState {
    /// The session op set by the master agent. The last op set wins.
    session_op: Arc<Mutex<Option<SessionOp>>>,
    /// The campaign that agent command tools are allowed to modify.
    campaign: Arc<Mutex<Campaign>>,
    /// Flag flipped to true on campaign mutation.
    mutated: Arc<AtomicBool>,
}

impl RoundState {
    pub fn new(campaign: Campaign) -> Self {
        RoundState {
            session_op: Arc::new(Mutex::new(None)),
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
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
        // Take a working copy, avoiding accidental invalid campaign states.
        let mut work = self.campaign.lock().unwrap().clone();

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
            *self.campaign.lock().unwrap() = work;
            self.mutated.store(true, Ordering::Relaxed);
        }

        (result, record)
    }

    /// Lock the shared campaign and run a function that borrows it.
    pub fn with_campaign<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&Campaign) -> T,
    {
        f(&self.campaign.lock().unwrap())
    }

    /// Set the session op of the round. One op per round, the last one wins:
    /// the op set before is returned, so a session tool can tell the agent.
    pub fn set_op(&self, op: SessionOp) -> Option<SessionOp> {
        self.session_op.lock().unwrap().replace(op)
    }

    /// Take the session op of the round, leaving the slot empty.
    pub fn take_op(&self) -> Option<SessionOp> {
        self.session_op.lock().unwrap().take()
    }

    /// Return a clone of the stored campaign if any command mutated it; `None` otherwise.
    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.mutated
            .load(Ordering::Relaxed)
            .then(|| self.campaign.lock().unwrap().clone())
    }
}

/// Round-lifetime accumulative ledger.
/// Records actions taken by all agents, and the transcripts + usage counts of worker agents.
///
/// A worker that streams has an open fold here. The fold lives in the ledger, not on the stack
/// of the worker future, so it survives when the future is dropped. When the worker ends, its
/// final response is the transcript. A worker that ends with no final response leaves its fold.
///
/// The ledger also keeps the settled tool results of each agent, see [`SettledResults`].
#[derive(Debug, Clone)]
pub struct RoundLedger {
    /// Command log accumulator for final prompt output.
    commands: Arc<Mutex<Vec<CommandRecord>>>,
    /// Transcripts of workers that ended.
    workers: Arc<Mutex<HashMap<WorkerId, Vec<Message>>>>,
    /// Token usage of workers that ended.
    worker_usage: Arc<Mutex<HashMap<WorkerId, TokenUsage>>>,
    /// Folds of workers that started and did not end yet.
    open: Arc<Mutex<HashMap<WorkerId, TranscriptFold>>>,
    /// Results of the tool calls that resolved, per agent (master keyed `None`),
    /// in the order they resolved.
    settled: Arc<Mutex<HashMap<Option<WorkerId>, Vec<ToolResult>>>>,
}

impl RoundLedger {
    pub fn new() -> Self {
        Self {
            commands: Arc::new(Mutex::new(Vec::new())),
            workers: Arc::new(Mutex::new(HashMap::new())),
            worker_usage: Arc::new(Mutex::new(HashMap::new())),
            open: Arc::new(Mutex::new(HashMap::new())),
            settled: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Keep the result of a tool call of an agent the moment the call resolves.
    pub fn settle_call(&self, worker_id: Option<&WorkerId>, result: ToolResult) {
        self.settled
            .lock()
            .unwrap()
            .entry(worker_id.cloned())
            .or_default()
            .push(result);
    }

    /// Take the settled tool results of an agent. See [`TranscriptFold::finish`].
    pub fn take_settled(&self, worker_id: Option<&WorkerId>) -> Vec<ToolResult> {
        self.settled
            .lock()
            .unwrap()
            .remove(&worker_id.cloned())
            .unwrap_or_default()
    }

    /// Open a fold for a worker that starts to stream. `prompt` is its first message.
    pub fn open_worker(&self, worker_id: &WorkerId, prompt: &str) {
        self.open.lock().unwrap().insert(
            worker_id.clone(),
            TranscriptFold::new(Message::user_text(prompt)),
        );
    }

    /// Fold one stream event of an open worker.
    pub fn feed_worker(&self, worker_id: &WorkerId, event: &PromptEvent) {
        if let Some(fold) = self.open.lock().unwrap().get_mut(worker_id) {
            fold.feed(event);
        }
    }

    /// End a worker run. When the worker recorded no transcript, it died before its
    /// final response, and its fold becomes its transcript and usage.
    pub fn close_worker(&self, worker_id: &WorkerId) {
        let Some(fold) = self.open.lock().unwrap().remove(worker_id) else {
            return;
        };
        let settled = self.take_settled(Some(worker_id));
        if self.workers.lock().unwrap().contains_key(worker_id) {
            return;
        }
        let (messages, usage) = fold.finish(settled);
        self.record_worker_transcript(worker_id, messages);
        self.record_worker_usage(worker_id, usage);
    }

    /// End every worker run that is still open, as [`RoundLedger::close_worker`] does.
    /// Returns the ids of the closed workers.
    pub fn close_open_workers(&self) -> Vec<WorkerId> {
        let ids: Vec<WorkerId> = self.open.lock().unwrap().keys().cloned().collect();
        for id in &ids {
            self.close_worker(id);
        }
        ids
    }

    /// Record a campaign command invocation.
    pub fn record_command(&self, cmd: CommandRecord) {
        self.commands.lock().unwrap().push(cmd);
    }

    /// Record a worker transcript at the end of its prompt run.
    pub fn record_worker_transcript(&self, worker_id: &WorkerId, mut messages: Vec<Message>) {
        stamp_correlation_keys(&mut messages);
        self.workers
            .lock()
            .unwrap()
            .insert(worker_id.clone(), messages);
    }

    /// Record a worker's aggregated token usage at the end of its prompt run.
    pub fn record_worker_usage(&self, worker_id: &WorkerId, usage: TokenUsage) {
        self.worker_usage
            .lock()
            .unwrap()
            .insert(worker_id.clone(), usage);
    }

    /// Get an owned clone of the stored command log.
    pub fn get_command_log(&self) -> Vec<CommandRecord> {
        self.commands.lock().unwrap().clone()
    }

    /// Get an owned clone of the stored worker message output.
    pub fn get_worker_transcripts(&self) -> HashMap<WorkerId, Vec<Message>> {
        self.workers.lock().unwrap().clone()
    }

    /// Get an owned clone of the stored worker token usage.
    pub fn get_worker_usage(&self) -> HashMap<WorkerId, TokenUsage> {
        self.worker_usage.lock().unwrap().clone()
    }
}

impl Default for RoundLedger {
    fn default() -> Self {
        Self::new()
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

/// Round-lifetime bundle used to build worker agents mid-round with fresh campaign context.
#[derive(Clone)]
pub struct AgentFactory {
    /// Tera instance used to generate fresh agent context on-demand.
    tera: Arc<Tera>,
    /// Harness config used to start this prompt.
    config: Arc<Config>,
    /// Live connection to the LLM provider.
    provider: ProviderClient,
    /// Round state references.
    state: RoundState,
}

#[derive(Clone, Debug)]
struct AgentContext {
    /// Model to run this agent on.
    pub model_id: String,
    /// Rendered preamble (system prompt) text.
    pub preamble: String,
    /// Rendered context documents.
    pub docs: Vec<String>,
}

impl AgentFactory {
    pub fn new(
        tera: Arc<Tera>,
        config: Arc<Config>,
        provider: ProviderClient,
        state: RoundState,
    ) -> Self {
        Self {
            tera,
            config,
            provider,
            state,
        }
    }

    pub fn state(&self) -> &RoundState {
        &self.state
    }

    /// Render the preamble and context documents of a persona against the current campaign.
    /// Picks `master_model_id`, `worker_model_id` or `scout_model_id` from the config based on the persona.
    fn render_agent_context(&self, persona: &Persona) -> Result<AgentContext, tera::Error> {
        let tera_cx = templating::create_tera_context(&self.state);

        let model_id = match persona.role {
            Role::Master => &self.config.master_model_id,
            Role::Worker => &self.config.worker_model_id,
            Role::Scout => &self.config.scout_model_id,
        }
        .clone();

        let preamble = self.tera.render(persona.preamble.as_ref(), &tera_cx)?;
        let docs = persona
            .docs
            .iter()
            .map(|doc| self.tera.render(doc.as_ref(), &tera_cx))
            .collect::<Result<Vec<String>, _>>()?;

        Ok(AgentContext {
            model_id,
            preamble,
            docs,
        })
    }

    /// Build a ready `rig` agent for this persona.
    ///
    /// Renders the persona templates against the current campaign in `env`,
    /// then wires up the persona tools plus one worker tool per worker persona.
    pub fn build_agent(&self, persona: Persona, env: &AgentToolEnv) -> Result<Agent, tera::Error> {
        let agent_cx = self.render_agent_context(&persona)?;

        let cmd_env = env.cmd_env();
        let session_env = env.session_env();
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

        let mut builder = AgentBuilder::new(self.provider.model(&agent_cx.model_id))
            .name(persona.name)
            .description(persona.description)
            .preamble(&agent_cx.preamble)
            .default_max_turns(persona.max_turns)
            .add_hook(SettledResults {
                worker_id: env.worker_id.clone(),
                ledger: env.ledger.clone(),
                sink: env.sink.clone(),
                calls: env.calls.clone(),
            })
            .tool_server_handle(server.run());
        if let Some(params) = self.config.provider_choice.agent_params(&agent_cx.model_id) {
            builder = builder.additional_params(params);
        }
        // Submit each context document by folding the builder
        Ok(agent_cx
            .docs
            .into_iter()
            .fold(builder, |builder, doc| builder.context(doc))
            .build())
    }
}

/// An user-facing info dump of what happened to the campaign after a command invocation.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export_to = "dm/")]
pub struct CommandRecord {
    /// ID of the worker that executed the command
    pub worker_id: Option<WorkerId>,
    /// Unique command identifier string
    pub cmd_id: String,
    /// Command name, snake_case
    pub name: String,
    /// Command icon(s)
    pub icon: String,
    /// Short description of command intent
    pub summary: String,
    /// If the command run was successful
    pub success: bool,
    /// If the command modified the campaign
    pub mutated: bool,
    /// Rendered markdown of the output document, or the error text on failure.
    pub message: String,
}

impl CommandRecord {
    /// Build a record from the name, icon and summary of a command
    /// and the result of its invocation.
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
mod settled_tests {
    use rig::tool::{ToolExecutionError, ToolOutput, ToolResult as RigToolResult};

    use super::*;
    use crate::message::{
        AssistantContent, ToolCall, ToolFunction, ToolResultContent, UserContent,
    };

    fn tool_call(name: &str) -> EffectKind {
        EffectKind::ToolCall {
            name: name.to_string(),
            args: "{}".to_string(),
        }
    }

    fn text_of(result: &ToolResult) -> &str {
        match &result.content[..] {
            [ToolResultContent::Text { text }] => text,
            other => panic!("expected one text item, got {other:?}"),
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
        ledger.open_worker(&worker, "look up the gate");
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
        ledger.close_worker(&worker);
        let transcript = &ledger.get_worker_transcripts()[&worker];
        let [
            _,
            Message::Assistant { content: calls },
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
        ledger.open_worker(&worker, "look up the gate");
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

        ledger.close_worker(&worker);

        let transcript = &ledger.get_worker_transcripts()[&worker];
        let [
            _,
            Message::Assistant { content: calls },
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
