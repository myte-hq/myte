//! Agent-round infrastructure. This is what exposes the game engine to the agent's toolset
//! and collects for the final [`PromptOutput`](crate::prompt::PromptOutput).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::Command;
use myte_core::document::Print;
use rig::prelude::{Agent, AgentBuilder};
use rig::tool::RegisteredTool;
use rig::tool::server::ToolServer;
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::config::Config;
use crate::event::PromptEvent;
use crate::fold::TranscriptFold;
use crate::message::{Message, stamp_correlation_keys};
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
}

impl RoundLedger {
    pub fn new() -> Self {
        Self {
            commands: Arc::new(Mutex::new(Vec::new())),
            workers: Arc::new(Mutex::new(HashMap::new())),
            worker_usage: Arc::new(Mutex::new(HashMap::new())),
            open: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Open a fold for a worker that starts to stream. `prompt` is its first message.
    pub fn open_worker(&self, worker_id: &WorkerId, prompt: &str) {
        self.open
            .lock()
            .unwrap()
            .insert(worker_id.clone(), TranscriptFold::new(prompt));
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
        if self.workers.lock().unwrap().contains_key(worker_id) {
            return;
        }
        let (messages, usage) = fold.finish();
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
        let mut server = ToolServer::new();
        for tool in persona.tools {
            server = server.registered_tool(tool);
        }
        for spec in persona.cmd_specs {
            let tool: RegisteredTool = spec(&cmd_env);
            server = server.registered_tool(tool);
        }
        for persona_builder in persona.workers {
            server = server.dynamic_tool(worker_tool(persona_builder, env.clone()));
        }

        let mut builder = AgentBuilder::new(self.provider.model(&agent_cx.model_id))
            .name(persona.name)
            .description(persona.description)
            .preamble(&agent_cx.preamble)
            .default_max_turns(persona.max_turns)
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
