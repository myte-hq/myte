use myte_core::campaign::Campaign;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::ToolDyn;

use crate::config::Config;

pub mod masters;
pub mod workers;

#[derive(bon::Builder)]
pub struct Persona {
    #[builder(into)]
    pub name: String,
    #[builder(into)]
    pub description: String,

    #[builder(into)]
    pub preamble: String,
    #[builder(default)]
    pub context: Vec<String>,

    #[builder(default = Box::new(Vec::new))]
    pub tools: Box<dyn Fn() -> Vec<Box<dyn ToolDyn>>>,

    #[builder(default)]
    pub workers: Vec<Persona>,
}

impl Persona {
    pub fn build_agent<C>(
        &self,
        client: &C,
        config: &Config,
        tera: &tera::Tera,
        tera_cx: &tera::Context,
    ) -> Result<Agent<C::CompletionModel>, tera::Error>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
    {
        let mut tools = (self.tools)();

        for worker in &self.workers {
            let agent = worker.build_agent(client, config, tera, tera_cx)?;
            tools.push(Box::new(agent));
        }

        let builder = client
            .agent(&config.model_id)
            .description(&self.description)
            .tools(tools)
            .preamble(&tera.render(&self.preamble, tera_cx)?);

        // Submit each context document by folding the builder
        let agent = self
            .context
            .iter()
            .fold(builder, |builder, doc| builder.context(doc))
            .build();

        Ok(agent)
    }
}
