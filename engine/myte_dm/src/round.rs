//! Agent-round infrastructure. This is what exposes the game engine to the agent's toolset
//! and collects for the final [`PromptOutput`](crate::prompt::PromptOutput).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::Command;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::{Tool, ToolDyn};
use serde::{Deserialize, Serialize};
use tera::Tera;
use ts_rs::TS;

use crate::config::Config;
use crate::message::Message;
use crate::persona::{Persona, Role};
use crate::tools::{AgentToolEnv, WorkerId, WorkerTool};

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
    worker_transcripts: Arc<Mutex<HashMap<WorkerId, Vec<Message>>>>,
}

impl RoundLedger {
    pub fn new() -> Self {
        Self {
            commands: Arc::new(Mutex::new(Vec::new())),
            worker_transcripts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Record a campaign command invocation.
    pub fn record_command(&self, cmd: CommandRecord) {
        self.commands.lock().unwrap().push(cmd);
    }

    /// Record a worker transcript at the end of its prompt run.
    pub fn record_worker_transcript(&self, worker_id: &WorkerId, messages: Vec<Message>) {
        self.worker_transcripts
            .lock()
            .unwrap()
            .insert(worker_id.clone(), messages);
    }

    /// Get an owned clone of the stored command log.
    pub fn get_command_log(&self) -> Vec<CommandRecord> {
        self.commands.lock().unwrap().clone()
    }

    /// Get an owned clone of the stored worker message output.
    pub fn get_worker_transcripts(&self) -> HashMap<WorkerId, Vec<Message>> {
        self.worker_transcripts.lock().unwrap().clone()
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
        let tera_cx = {
            let c = self.state.campaign.lock().unwrap();
            let mut tera_cx = tera::Context::new();
            tera_cx.insert("campaign", &*c);
            tera_cx
        };

        let model_id = match persona.role {
            Role::Master => &self.config.master_model_id,
            Role::Worker => &self.config.worker_model_id,
            Role::Scout => todo!(),
        }
        .clone();
        let preamble = self.tera.render(persona.preamble.as_ref(), &tera_cx)?;
        let context = persona
            .context
            .iter()
            .map(|doc| self.tera.render(doc.as_ref(), &tera_cx))
            .collect::<Result<Vec<String>, _>>()?;

        Ok(AgentContext {
            model_id,
            preamble,
            docs: context,
        })
    }

    /// Build a ready `rig` agent for this persona.
    ///
    /// Renders the persona templates against the current campaign in `env`,
    /// then wires up the persona tools plus one [`WorkerTool`] per worker persona.
    pub fn build_agent<C>(
        &self,
        client: Arc<C>,
        persona: Persona,
        env: &AgentToolEnv,
    ) -> Result<Agent<C::CompletionModel>, tera::Error>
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

        let builder = client
            .agent(&agent_cx.model_id)
            .name(persona.name)
            .description(persona.description)
            .tools(tools)
            .default_max_turns(persona.max_turns)
            // .additional_params(json!({"parallel_tool_calls": false}))
            .preamble(&agent_cx.preamble);

        // Submit each context document by folding the builder
        Ok(agent_cx
            .docs
            .into_iter()
            .fold(builder, |builder, doc| builder.context(&doc))
            .build())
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
    /// Short message detailing success/error reasons
    pub message: String,
    /// On success, carries command output data as JSON
    #[ts(type = "unknown | null")]
    pub data: Option<serde_json::Value>,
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
        O: Display + Serialize,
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
                Ok(output) => output.to_string(),
                Err(error) => error.to_string(),
            },
            data: result
                .as_ref()
                .ok()
                .and_then(|output| serde_json::to_value(output).ok()),
        }
    }
}
