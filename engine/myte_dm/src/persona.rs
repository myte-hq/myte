use myte_core::campaign::Campaign;
use myte_core::ops::CampaignOp;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::ToolDyn;

use crate::config::Config;
use crate::tools::OpTool;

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
        &self.0
    }
}

pub struct Persona {
    pub name: &'static str,
    pub description: &'static str,

    pub preamble: TemplateRef,
    pub context: Vec<TemplateRef>,

    pub tools: Vec<Box<dyn ToolDyn>>,
    pub workers: Vec<Persona>,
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

    pub fn with_op<T: CampaignOp>(mut self, op: T) -> Self {
        self.tools.push(Box::new(OpTool::new(op)));
        self
    }

    pub fn with_worker(mut self, worker: Persona) -> Self {
        self.workers.push(worker);
        self
    }

    pub fn build_agent<C>(
        self,
        client: &C,
        config: &Config,
        tera: &tera::Tera,
        tera_cx: &tera::Context,
    ) -> Result<Agent<C::CompletionModel>, tera::Error>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let mut tools = self.tools;

        for worker in self.workers {
            let agent = worker.build_agent(client, config, tera, tera_cx)?;
            tools.push(Box::new(agent));
        }

        let builder = client
            .agent(&config.model_id)
            .description(self.description)
            .tools(tools)
            .preamble(&tera.render(self.preamble.as_ref(), tera_cx)?);

        // Submit each context document by folding the builder
        let agent = self
            .context
            .iter()
            .fold(builder, |builder, doc| builder.context(doc.as_ref()))
            .build();

        Ok(agent)
    }
}
