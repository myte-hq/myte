use myte_core::command::CommandRegistry;
use std::sync::mpsc::Sender;
use tera::Tera;

use crate::Result;
use crate::config::Config;
use crate::persona::PersonaRender;
use crate::prompt::{CommandOutput, Prompt, PromptOutput, PromptStream};
use crate::provider::ProviderBackend;
use crate::tools::ToolContext;

/// Agent harness state; holds a connection to an LLM provider as well as engine-only config for a campaign session.
pub struct Harness {
    backend: ProviderBackend,
    commands: CommandRegistry,
    config: Config,
    tera: Tera,
}

impl Harness {
    pub fn new(config: Config) -> Result<Self> {
        let backend = ProviderBackend::new(&config)?;
        Ok(Harness {
            backend,
            commands: CommandRegistry::default(),
            config,
            tera: Tera::new(),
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
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (persona, tool_cx) = self.prepare(&prompt, Some(cmd_tx))?;
        let stream = self
            .backend
            .stream_prompt(
                persona,
                tool_cx,
                cmd_rx,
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
        cmd_log_tx: Option<Sender<CommandOutput>>,
    ) -> Result<(PersonaRender, ToolContext)> {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", prompt.campaign());
        let persona = prompt.mode().persona().render(&self.tera, &tera_cx)?;
        let tool_cx = ToolContext::new(prompt.campaign().clone(), cmd_log_tx);
        Ok((persona, tool_cx))
    }

    // TODO: Fn's for working with commands (register, run, list, ...)
}
