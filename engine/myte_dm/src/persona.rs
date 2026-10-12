//! Agent persona system

use myte_core::command::Command;
use rig::prelude::Tool;
use rig::tool::RegisteredTool;

use crate::tools::{CmdTool, CmdToolEnv, SessionToolEnv};

pub mod masters;
pub mod scouts;
pub mod workers;

/// A static text slice interpreted as a template reference path.
/// An external tool cal walk all TemplateRef::from(..) calls in the codebase
/// and build a list of templates the harness expects, so one doesn't have to guess or rely on a central registy.
pub struct TemplateRef(&'static str);

impl From<&'static str> for TemplateRef {
    fn from(value: &'static str) -> Self {
        Self(value)
    }
}

impl AsRef<str> for TemplateRef {
    fn as_ref(&self) -> &str {
        self.0
    }
}

pub type CmdSpec = Box<dyn FnOnce(&CmdToolEnv) -> RegisteredTool + Send>;

/// Builder for a session tool with access to round state. Master personas only:
/// the tool sets the session op of the whole round, see [`crate::session`].
pub type SessionSpec = Box<dyn FnOnce(&SessionToolEnv) -> RegisteredTool + Send>;

/// Configuration for an agent persona.
/// Context and preamble are template names must be rendered in a tera context to be useful.
/// ---
/// Personas are built on-demand and consumed whenever an agent is created; prefer storing `fn() -> Persona` instead of storing Personas directly.
pub struct Persona {
    /// Role of this persona; master, worker or scout. Determines the model used on prompt.
    pub role: Role,
    /// Display name of the persona. Also used as the worker tool name.
    pub name: &'static str,
    /// Short description of what the persona does. Shown when delegating to workers.
    pub description: &'static str,

    /// Preamble (system prompt) template reference.
    pub preamble: TemplateRef,
    /// Context document template references, rendered into the knowledge of the agent.
    pub docs: Vec<TemplateRef>,

    /// Raw `rig` tools with no engine access.
    pub tools: Vec<RegisteredTool>,
    /// Campaign command specs, builders to create command tools with access to shared state.
    pub cmd_specs: Vec<CmdSpec>,
    /// Session tool specs, builders to create session tools with access to the
    /// session op of the round. Only master personas fill this; workers never
    /// steer the session.
    pub session_tools: Vec<SessionSpec>,
    /// Worker and scout personas this persona can delegate to, exposed as tools.
    pub workers: Vec<fn() -> Persona>,
    /// Cap on agent loop turns per prompt.
    pub max_turns: usize,
}

/// Persona role; determines model used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Player-facing, prose-writing, engine knowledge,
    /// lots of complex task management. Best for big brain model.
    Master,
    /// Gets clear instructions, handles
    /// a lot of tools, has to handle errors decently.
    /// Best for medium-sized, coding oriented model.
    Worker,
    /// Reserved for delegated tasks that are very straight forward, like browsing lore.
    /// Small, cheap, fast models. Low expectations.
    Scout,
}

impl Persona {
    /// New persona with a name, description and preamble template.
    /// Starts with no context docs, no tools, no workers and a default of 10 max turns.
    pub fn new(
        role: Role,
        name: &'static str,
        description: &'static str,
        preamble: TemplateRef,
    ) -> Self {
        Self {
            role,
            name,
            description,
            preamble,
            docs: Vec::new(),
            tools: Vec::new(),
            cmd_specs: Vec::new(),
            session_tools: Vec::new(),
            workers: Vec::new(),
            max_turns: 10,
        }
    }

    /// Add a context document template.
    pub fn with_doc(mut self, doc: TemplateRef) -> Self {
        self.docs.push(doc);
        self
    }

    /// Add a raw `rig` tool.
    pub fn with_tool<T: Tool + 'static>(mut self, tool: T) -> Self {
        self.tools.push(RegisteredTool::from_tool(tool));
        self
    }

    /// Add a campaign [`Command`] as a tool. See [`CmdTool`].
    pub fn with_cmd<T: Command>(mut self, cmd: T) -> Self {
        self.push_cmd(cmd);
        self
    }

    fn push_cmd<T: Command>(&mut self, cmd: T) {
        self.cmd_specs.push(Box::new(move |env: &CmdToolEnv| {
            RegisteredTool::from_tool(CmdTool::new(cmd, env))
        }));
    }

    /// Add a group of campaign commands via a visitor function,
    /// for example [`lore::commands`](myte_core::lore::commands).
    pub fn with_cmd_group<F>(mut self, group: F) -> Self
    where
        F: Fn(&mut Self),
    {
        group(&mut self);
        self
    }

    /// Add a session tool built from a [`SessionToolEnv`], for example
    /// [`CheckpointTool::new`](crate::tools::CheckpointTool::new). Master personas only.
    pub fn with_session_tool<T: Tool + 'static>(mut self, make: fn(&SessionToolEnv) -> T) -> Self {
        self.session_tools
            .push(Box::new(move |env| RegisteredTool::from_tool(make(env))));
        self
    }

    /// Add a worker or scout persona this persona can delegate to, by builder function.
    pub fn with_worker(mut self, persona_fn: fn() -> Persona) -> Self {
        self.workers.push(persona_fn);
        self
    }
}

impl myte_core::command::Register for Persona {
    fn register<C: Command>(&mut self, cmd: C) {
        self.push_cmd(cmd);
    }
}
