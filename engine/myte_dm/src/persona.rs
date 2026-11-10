//! Personas: what an agent of a round is. A persona names its templates, its tools
//! and the workers it can delegate to. [`AgentFactory`](crate::round::AgentFactory)
//! turns a persona into an agent.

use myte_core::command::Command;
use myte_core::inspect::Inspect;
use myte_core::search::Search;
use rig::prelude::Tool;
use rig::tool::RegisteredTool;

use crate::tools::{CmdTool, CmdToolEnv, SessionToolEnv};

pub mod masters;
pub mod scouts;
pub mod workers;

/// The name of a template that the harness must hold.
/// `scripts/list-templates.ts` collects every `TemplateRef::from(..)` call in `persona/`,
/// so the list of expected templates needs no central registry.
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

/// Building an agent consumes its persona: store `fn() -> Persona`, not a `Persona`.
pub struct Persona {
    pub role: Role,
    /// Display name of the persona. Also used as the worker tool name.
    pub name: &'static str,
    /// Short description of what the persona does. Shown when delegating to workers.
    pub description: &'static str,

    /// System prompt template.
    pub preamble: TemplateRef,
    /// Context document templates.
    pub docs: Vec<TemplateRef>,

    /// Raw `rig` tools with no engine access.
    pub tools: Vec<RegisteredTool>,
    /// Campaign command tools. Built per agent, since they need the round env.
    pub cmd_specs: Vec<CmdSpec>,
    /// Only master personas fill this. Workers never steer the session.
    pub session_tools: Vec<SessionSpec>,
    /// Worker and scout personas this persona can delegate to, exposed as tools.
    pub workers: Vec<fn() -> Persona>,
    /// Cap on agent loop turns per prompt.
    pub max_turns: usize,
}

/// The default cap on agent loop turns per prompt, see [`Persona::max_turns`].
pub const DEFAULT_MAX_TURNS: usize = 100;

/// Picks the model of the agent, see [`Config`](crate::config::Config).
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
    /// Starts with no context docs, no tools, no workers and [`DEFAULT_MAX_TURNS`].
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
            max_turns: DEFAULT_MAX_TURNS,
        }
    }

    pub fn with_doc(mut self, doc: TemplateRef) -> Self {
        self.docs.push(doc);
        self
    }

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

    /// Add the lookup commands `inspect` and `search`. They read the campaign through the lookup
    /// viewer of the round: an Action Master round and its workers see only what the active
    /// character sees. See [`PlayFacts::lookup`](crate::round::PlayFacts::lookup).
    pub fn with_lookups(mut self) -> Self {
        self.cmd_specs.push(Box::new(|env: &CmdToolEnv| {
            RegisteredTool::from_tool(CmdTool::new(Inspect::new(env.lookup_viewer()), env))
        }));
        self.cmd_specs.push(Box::new(|env: &CmdToolEnv| {
            RegisteredTool::from_tool(CmdTool::new(Search::new(env.lookup_viewer()), env))
        }));
        self
    }

    /// Add a group of campaign commands via a visitor function,
    /// for example [`lore::commands`](myte_core::campaign::lore::commands).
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
