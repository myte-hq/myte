use myte_core::command::Command;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::ToolDyn;
use serde_json::json;

use crate::config::Config;
use crate::tools::{CmdTool, WorkerTool};

pub mod masters;
pub mod workers;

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

/// Configuration for an agent persona
/// Context and preamble are template names must be rendered in a tera context to be useful.
pub struct Persona {
    pub name: &'static str,
    pub description: &'static str,

    pub preamble: TemplateRef,
    pub context: Vec<TemplateRef>,

    pub tools: Vec<Box<dyn ToolDyn>>,
    pub workers: Vec<Persona>,
    pub max_turns: usize,
}

/// Configuration for an agent persona with LLM context
/// documents in rendered form, ready for building an agent
pub struct PersonaRender {
    pub name: &'static str,
    pub description: &'static str,

    pub preamble: String,
    pub context: Vec<String>,

    pub tools: Vec<Box<dyn ToolDyn>>,
    pub workers: Vec<PersonaRender>,
    pub max_turns: usize,
}

impl Persona {
    pub fn new(name: &'static str, description: &'static str, preamble: TemplateRef) -> Self {
        Self {
            name,
            description,
            preamble,
            context: Vec::new(),
            tools: Vec::new(),
            workers: Vec::new(),
            max_turns: 10,
        }
    }

    pub fn with_doc(mut self, doc: TemplateRef) -> Self {
        self.context.push(doc);
        self
    }

    pub fn with_tool(mut self, tool: impl Into<Box<dyn ToolDyn>>) -> Self {
        self.tools.push(tool.into());
        self
    }

    pub fn with_cmd<T: Command>(mut self, cmd: T) -> Self {
        self.tools.push(Box::new(CmdTool::new(cmd)));
        self
    }

    pub fn with_cmd_group<F>(mut self, group: F) -> Self
    where
        F: Fn(&mut Self),
    {
        group(&mut self);
        self
    }

    pub fn with_worker(mut self, worker: Persona) -> Self {
        self.workers.push(worker);
        self
    }

    pub fn render(
        self,
        tera: &tera::Tera,
        tera_cx: &tera::Context,
    ) -> Result<PersonaRender, tera::Error> {
        Ok(PersonaRender {
            name: self.name,
            description: self.description,
            preamble: tera.render(self.preamble.as_ref(), tera_cx)?,
            context: self
                .context
                .into_iter()
                .map(|doc| tera.render(doc.as_ref(), tera_cx))
                .collect::<Result<_, _>>()?,
            tools: self.tools,
            workers: self
                .workers
                .into_iter()
                .map(|worker| worker.render(tera, tera_cx))
                .collect::<Result<_, _>>()?,
            max_turns: self.max_turns,
        })
    }
}

impl PersonaRender {
    pub fn build_agent<C>(self, client: &C, config: &Config) -> Agent<C::CompletionModel>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let mut tools = self.tools;

        for worker in self.workers {
            let name = worker.name.to_string();
            let desc = worker.description.to_string();

            let agent = worker.build_agent(client, config);
            tools.push(Box::new(WorkerTool::new(agent, name, desc)));
        }

        let builder = client
            .agent(&config.model_id)
            .name(self.name)
            .description(self.description)
            .tools(tools)
            .default_max_turns(self.max_turns)
            // .additional_params(json!({"parallel_tool_calls": false}))
            .preamble(&self.preamble);

        // Submit each context document by folding the builder
        self.context
            .iter()
            .fold(builder, |builder, doc| builder.context(doc))
            .build()
    }
}

impl myte_core::command::Register for Persona {
    fn register<C: Command>(&mut self, cmd: C) {
        self.tools.push(Box::new(CmdTool::new(cmd)));
    }
}
