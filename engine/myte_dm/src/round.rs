//! Agent-round infrastructure. This is what exposes the game engine to the agent's toolset
//! and collects for the final [`PromptOutput`](crate::prompt::PromptOutput).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::Command;
use myte_core::document::Print;
use rig_core::agent::Agent;
use rig_core::agent::hook::{AgentHook, Flow, HookContext, StepEvent, StepEventKind};
use rig_core::client::CompletionClient;
use rig_core::completion::CompletionModel;
use rig_core::tool::{Tool, ToolDyn, ToolOutcome};
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::config::Config;
use crate::message::{Message, ToolResultContent, UserContent, stamp_correlation_keys};
use crate::persona::{Persona, Role};
use crate::templating;
use crate::tools::{AgentToolEnv, WorkerId, WorkerTool};
use crate::usage::TokenUsage;

/// Round-lifetime shared state used to let the agent update campaign state.
#[derive(Debug, Clone)]
pub struct RoundState {
    /// The campaign that agent command tools are allowed to modify.
    campaign: Arc<Mutex<Campaign>>,
    /// Flag flipped to true on campaign mutation.
    mutated: Arc<AtomicBool>,
}

impl RoundState {
    pub fn new(campaign: Campaign) -> Self {
        RoundState {
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Invoke a command, potentially modifying the stored campaign.
    /// Builds and returns a [`CommandRecord`] along with the command result.
    pub fn invoke_command<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
        worker_id: Option<WorkerId>,
    ) -> (Result<T::Output, T::Error>, CommandRecord) {
        // Take a working copy, avoiding accidental invalid campaign states.
        let mut work = self.campaign.lock().unwrap().clone();

        let cmd_id = nanoid::nanoid!();
        let icon = cmd.icon().to_string();
        let summary = cmd.summary(&args, &work);

        let result = cmd.invoke(args, &mut work);

        let mutated = result.is_ok() && T::MUTATES;
        if mutated {
            *self.campaign.lock().unwrap() = work;
            self.mutated.store(true, Ordering::Relaxed);
        }

        let record = CommandRecord::new(
            worker_id,
            cmd_id,
            T::CMD_NAME.to_string(),
            icon,
            summary,
            &result,
            mutated,
        );
        (result, record)
    }

    /// Lock the shared campaign and run a function that borrows it.
    pub fn with_campaign<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&Campaign) -> T,
    {
        f(&self.campaign.lock().unwrap())
    }

    /// Return a clone of the stored campaign if any command mutated it; `None` otherwise.
    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.mutated
            .load(Ordering::Relaxed)
            .then(|| self.campaign.lock().unwrap().clone())
    }
}

/// Round-lifetime accumulative ledger.
#[derive(Debug, Clone)]
pub struct RoundLedger {
    /// Command log accumulator for final prompt output.
    commands: Arc<Mutex<Vec<CommandRecord>>>,
    /// Final text accumulator for workers, gathered from their End events.
    workers: Arc<Mutex<HashMap<WorkerId, Vec<Message>>>>,
    /// Token usage accumulator for workers, gathered from their End events.
    worker_usage: Arc<Mutex<HashMap<WorkerId, TokenUsage>>>,
}

impl RoundLedger {
    pub fn new() -> Self {
        Self {
            commands: Arc::new(Mutex::new(Vec::new())),
            workers: Arc::new(Mutex::new(HashMap::new())),
            worker_usage: Arc::new(Mutex::new(HashMap::new())),
        }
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

/// Per-agent-run record of tool execution outcomes.
///
/// `rig` drops the structured [`ToolOutcome`] when it folds a result into the
/// message history; only the model-visible text survives there. This log keeps
/// the outcome knowledge alive so the engine can stamp `is_error` onto both
/// streamed [`ToolResult`](crate::message::ToolResult) events and imported
/// transcript messages. One log lives per agent run (`build_agent`).
#[derive(Debug, Clone, Default)]
pub struct ToolOutcomeLog {
    inner: Arc<Mutex<LogInner>>,
}

#[derive(Debug, Default)]
struct LogInner {
    /// `rig` internal call id -> error flag. Keyed by the stream correlation id.
    by_call_id: HashMap<String, bool>,
    /// (provider call id, model-visible output) -> error flags in observation order.
    /// Keyed by the only stable identity a history message carries.
    results: HashMap<(String, String), Vec<bool>>,
}

impl ToolOutcomeLog {
    /// Record the outcome of one executed tool call.
    fn record(&self, internal_call_id: &str, call_id: Option<&str>, output: &str, error: bool) {
        let mut inner = self.inner.lock().unwrap();
        inner.by_call_id.insert(internal_call_id.to_string(), error);
        inner
            .results
            .entry((call_id.unwrap_or_default().to_string(), output.to_string()))
            .or_default()
            .push(error);
    }

    /// Look up the error flag of a streamed tool result by its stream correlation id.
    pub fn is_error(&self, internal_call_id: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .by_call_id
            .get(internal_call_id)
            .copied()
            .unwrap_or(false)
    }

    /// Stamp `is_error` onto every tool result of a transcript imported from `rig`.
    ///
    /// History messages carry no stream correlation ids, so results pair
    /// against hook records by (provider call id, result text), consumed in
    /// order per key. Synthetic results (invalid-call recovery feedback,
    /// "not executed" notices) match no record and stay non-error.
    /// Idempotent: occurrence counters restart on every call.
    pub fn stamp_messages(&self, messages: &mut [Message]) {
        let inner = self.inner.lock().unwrap();
        let mut occurrences: HashMap<(String, String), usize> = HashMap::new();
        for message in messages {
            let Message::User { content } = message else {
                continue;
            };
            for item in content {
                let UserContent::ToolResult { result } = item else {
                    continue;
                };
                let text = result
                    .content
                    .iter()
                    .map(|item| match item {
                        ToolResultContent::Text { text } => text.clone(),
                    })
                    .collect::<String>();
                let key = (result.id.clone(), text);
                let count = occurrences.get(&key).copied().unwrap_or(0);
                if let Some(error) = inner.results.get(&key).and_then(|flags| flags.get(count)) {
                    result.is_error = *error;
                }
                occurrences.insert(key, count + 1);
            }
        }
    }
}

/// Agent hook feeding a [`ToolOutcomeLog`] from the `rig` agent loop.
struct OutcomeRecorder {
    log: ToolOutcomeLog,
}

impl OutcomeRecorder {
    fn new(log: ToolOutcomeLog) -> Self {
        Self { log }
    }
}

impl<M: CompletionModel> AgentHook<M> for OutcomeRecorder {
    fn observes(&self, kind: StepEventKind) -> bool {
        matches!(kind, StepEventKind::ToolResult)
    }

    async fn on_event(&self, _ctx: &HookContext, event: StepEvent<'_, M>) -> Flow {
        if let StepEvent::ToolResult {
            tool_call_id,
            internal_call_id,
            result,
            outcome,
            ..
        } = event
        {
            self.log.record(
                internal_call_id,
                tool_call_id,
                result,
                matches!(outcome, ToolOutcome::Error(_)),
            );
        }
        Flow::cont()
    }
}

/// Round-lifetime bundle used to build worker agents mid-round with fresh campaign context.
#[derive(Clone)]
pub struct AgentFactory {
    /// Tera instance used to generate fresh agent context on-demand.
    tera: Arc<Tera>,
    /// Engine config used to start this prompt.
    config: Arc<Config>,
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
    pub fn new(tera: Arc<Tera>, config: Arc<Config>, state: RoundState) -> Self {
        Self {
            tera,
            config,
            state,
        }
    }

    pub fn state(&self) -> &RoundState {
        &self.state
    }

    /// Render the preamble and context documents of a persona against the current campaign.
    /// Picks `master_model_id` or `worker_model_id` from the config based on the persona.
    fn render_agent_context(&self, persona: &Persona) -> Result<AgentContext, tera::Error> {
        let tera_cx = templating::create_tera_context(&self.state);

        let model_id = match persona.role {
            Role::Master => &self.config.master_model_id,
            Role::Worker => &self.config.worker_model_id,
            Role::Scout => todo!(),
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

    /// Build a ready `rig` agent for this persona, along with the
    /// [`ToolOutcomeLog`] recording its tools' execution outcomes.
    ///
    /// Renders the persona templates against the current campaign in `env`,
    /// then wires up the persona tools plus one [`WorkerTool`] per worker persona.
    pub fn build_agent<C>(
        &self,
        client: Arc<C>,
        persona: Persona,
        env: &AgentToolEnv,
    ) -> Result<(Agent<C::CompletionModel>, ToolOutcomeLog), tera::Error>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
        WorkerTool<C>: Tool + 'static,
    {
        let agent_cx = self.render_agent_context(&persona)?;

        let cmd_env = env.cmd_env();
        let mut tools: Vec<Box<dyn ToolDyn>> = persona.tools;
        tools.extend(persona.cmd_specs.into_iter().map(|spec| spec(&cmd_env)));
        for persona_builder in persona.workers {
            tools.push(Box::new(WorkerTool::new(
                persona_builder,
                client.clone(),
                env.clone(),
            )));
        }

        let outcome_log = ToolOutcomeLog::default();

        let builder = client
            .agent(&agent_cx.model_id)
            .name(persona.name)
            .description(persona.description)
            .tools(tools)
            .default_max_turns(persona.max_turns)
            // .additional_params(json!({"parallel_tool_calls": false}))
            .preamble(&agent_cx.preamble)
            .add_hook(OutcomeRecorder::new(outcome_log.clone()));

        // Submit each context document by folding the builder
        Ok((
            agent_cx
                .docs
                .into_iter()
                .fold(builder, |builder, doc| builder.context(&doc))
                .build(),
            outcome_log,
        ))
    }
}

/// An user-facing info dump of what happened to the campaign after a command invocation.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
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
mod outcome_tests {
    use super::*;
    use crate::message::{Message, ToolResult, ToolResultContent, UserContent};

    fn user_result(id: &str, text: &str) -> Message {
        Message::User {
            content: vec![UserContent::ToolResult {
                result: ToolResult {
                    id: id.to_string(),
                    call_id: None,
                    internal_call_id: String::new(),
                    is_error: false,
                    content: vec![ToolResultContent::Text {
                        text: text.to_string(),
                    }],
                },
            }],
        }
    }

    #[test]
    fn stream_lookup_and_history_pairing() {
        let log = ToolOutcomeLog::default();
        log.record("call-1", Some("id-a"), "ok text", false);
        log.record("call-2", Some("id-a"), "boom", true);

        assert!(!log.is_error("call-1"));
        assert!(log.is_error("call-2"));
        assert!(!log.is_error("call-unknown"));

        // History carries provider ids only; pair by (id, text).
        let mut messages = vec![user_result("id-a", "ok text"), user_result("id-a", "boom")];
        let flags = |messages: &[Message]| {
            messages
                .iter()
                .map(|m| match m {
                    Message::User { content } => match &content[0] {
                        UserContent::ToolResult { result } => result.is_error,
                        _ => unreachable!(),
                    },
                    _ => unreachable!(),
                })
                .collect::<Vec<_>>()
        };
        log.stamp_messages(&mut messages);
        assert_eq!(flags(&messages), vec![false, true]);

        // Idempotent: stamping again does not shift the flags.
        log.stamp_messages(&mut messages);
        assert_eq!(flags(&messages), vec![false, true]);
    }

    #[test]
    fn repeated_identical_results_pair_in_order() {
        let log = ToolOutcomeLog::default();
        log.record("call-1", Some(""), "same output", true);
        log.record("call-2", Some(""), "same output", false);

        let mut messages = vec![
            user_result("", "same output"),
            user_result("", "same output"),
        ];
        log.stamp_messages(&mut messages);
        let flags: Vec<bool> = messages
            .iter_mut()
            .map(|m| match m {
                Message::User { content } => match &content[0] {
                    UserContent::ToolResult { result } => result.is_error,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(flags, vec![true, false]);
    }

    #[test]
    fn synthetic_results_stay_non_error() {
        let log = ToolOutcomeLog::default();
        log.record("call-1", Some(""), "executed fine", false);

        // Recovery feedback and "not executed" notices have no hook record.
        let mut messages = vec![
            user_result("", "tool not executed due to invalid peer"),
            user_result("", "executed fine"),
        ];
        log.stamp_messages(&mut messages);
        for message in &mut messages {
            let Message::User { content } = message else {
                unreachable!();
            };
            assert!(!matches!(
                &content[0],
                UserContent::ToolResult { result } if result.is_error
            ));
        }
    }
}
