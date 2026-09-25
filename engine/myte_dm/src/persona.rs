//! Agent persona system

use std::sync::Arc;

use myte_core::command::Command;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::{Tool, ToolDyn};

use crate::prompt::PromptContext;
use crate::tools::{CmdTool, WorkerTool};

pub mod masters;
pub mod workers;

/// A static text slice interpreted as a template reference path.
/// An external tool cal walk all TemplateRef::from(..) calls in the codebase
/// and build a list of templates the engine expects, so one doesn't have to guess or rely on a central registy.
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

/// Configuration for an agent persona.
/// Context and preamble are template names must be rendered in a tera context to be useful.
/// ---
/// Personas are built on-demand and consumed whenever an agent is created; prefer storing `fn() -> Persona` instead of storing Personas directly.
pub struct Persona {
    /// Role of this persona; master or worker. Determines the model used on prompt.
    pub role: Role,
    /// Display name of the persona. Also used as the worker tool name.
    pub name: &'static str,
    /// Short description of what the persona does. Shown when delegating to workers.
    pub description: &'static str,

    /// Preamble (system prompt) template reference.
    pub preamble: TemplateRef,
    /// Context document template references, rendered into the knowledge of the agent.
    pub context: Vec<TemplateRef>,

    /// Tools available to the agent of this persona.
    pub tools: Vec<Box<dyn ToolDyn>>,
    /// Worker personas this persona can delegate to, exposed as tools. See [`WorkerTool`].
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
            context: Vec::new(),
            tools: Vec::new(),
            workers: Vec::new(),
            max_turns: 10,
        }
    }

    /// Add a context document template.
    pub fn with_doc(mut self, doc: TemplateRef) -> Self {
        self.context.push(doc);
        self
    }

    /// Add a raw `rig` tool.
    pub fn with_tool(mut self, tool: impl Into<Box<dyn ToolDyn>> + 'static) -> Self {
        self.tools.push(tool.into());
        self
    }

    /// Add a campaign [`Command`] as a tool. See [`CmdTool`].
    pub fn with_cmd<T: Command>(mut self, cmd: T) -> Self {
        self.tools.push(Box::new(CmdTool::new(cmd)));
        self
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

    /// Add a worker persona this persona can delegate to, by builder function.
    pub fn with_worker(mut self, persona_fn: fn() -> Persona) -> Self {
        self.workers.push(persona_fn);
        self
    }

    /// Build a ready `rig` agent for this persona.
    ///
    /// Renders the persona templates against the current campaign in `prompt_cx`,
    /// then wires up the persona tools plus one [`WorkerTool`] per worker persona.
    pub fn build_agent<C>(
        self,
        client: Arc<C>,
        prompt_cx: &PromptContext,
    ) -> Result<Agent<C::CompletionModel>, tera::Error>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
        WorkerTool<C>: Tool + 'static,
    {
        let agent_cx = prompt_cx.render_agent_context(&self)?;

        let mut tools: Vec<Box<dyn ToolDyn>> = self.tools;

        for persona_builder in self.workers {
            tools.push(Box::new(WorkerTool::new(persona_builder, client.clone())));
        }

        let builder = client
            .agent(&agent_cx.model_id)
            .name(self.name)
            .description(self.description)
            .tools(tools)
            .default_max_turns(self.max_turns)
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

impl myte_core::command::Register for Persona {
    fn register<C: Command>(&mut self, cmd: C) {
        self.tools.push(Box::new(CmdTool::new(cmd)));
    }
}
