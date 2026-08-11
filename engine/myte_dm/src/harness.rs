use myte_core::ops::OpRegistry;
use std::sync::mpsc::Sender;
use tera::Tera;

use crate::Result;
use crate::config::Config;
use crate::persona::{Persona, PersonaRender, masters};
use crate::prompt::{OperationReport, Prompt, PromptMode, PromptOutput, PromptStream};
use crate::provider::ProviderBackend;
use crate::tools::ToolContext;

/// Agent harness state; holds a connection
/// to an LLM provider as well as engine-only
/// config for a campaign session.
pub struct Harness {
    backend: ProviderBackend,
    config: Config,
    tera: Tera,
    ops: OpRegistry,
}

impl Harness {
    pub fn new(config: Config) -> Result<Self> {
        let backend = ProviderBackend::new(&config)?;
        Ok(Harness {
            config,
            backend,
            tera: Tera::new(),
            ops: OpRegistry::default(),
        })
    }

    /// Insert (or replace) a template in the agent context templating engine.
    pub fn add_template(&mut self, name: &str, content: &str) {
        self.tera.add_raw_template(name, content).unwrap();
    }

    pub fn list_loaded_templates(&self) -> impl Iterator<Item = &str> {
        self.tera.get_template_names()
    }

    pub async fn stream_prompt(&self, prompt: Prompt<'_>) -> Result<PromptStream> {
        let (op_log_tx, op_log_rx) = std::sync::mpsc::channel();
        let (persona, tool_cx) = self.prepare(&prompt, Some(op_log_tx))?;
        let stream = self
            .backend
            .stream_prompt(
                persona,
                tool_cx,
                op_log_rx,
                &self.config,
                prompt.input(),
                prompt.history(),
            )
            .await;

        Ok(stream)
    }

    pub async fn prompt(&self, prompt: Prompt<'_>) -> Result<PromptOutput> {
        let (persona, tool_cx) = self.prepare(&prompt, None)?;
        self.backend
            .prompt(
                persona,
                tool_cx,
                &self.config,
                prompt.input(),
                prompt.history(),
            )
            .await
    }

    fn prepare(
        &self,
        prompt: &Prompt<'_>,
        op_log_tx: Option<Sender<OperationReport>>,
    ) -> Result<(PersonaRender, ToolContext)> {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", prompt.campaign());
        let persona = prompt.mode().persona().render(&self.tera, &tera_cx)?;
        let tool_cx = ToolContext::new(prompt.campaign().clone(), op_log_tx);
        Ok((persona, tool_cx))
    }
}
