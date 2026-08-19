use myte_core::campaign::Campaign;
use myte_core::command::{CommandEntry, CommandRegistry, CommandResult};
use std::sync::mpsc::Sender;
use tera::Tera;

use crate::Result;
use crate::config::Config;
use crate::persona::PersonaRender;
use crate::prompt::{CommandLogEntry, Prompt, PromptOutput, PromptStream};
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

    /// Insert (or replace) a LLM context template.
    pub fn add_template(&mut self, name: &str, content: &str) {
        self.tera.add_raw_template(name, content).unwrap();
    }

    /// List loaded LLM context templates.
    pub fn list_loaded_templates(&self) -> impl Iterator<Item = &str> {
        self.tera.get_template_names()
    }

    /// Get a command by name if it exists (snake_case)
    pub fn get_command(&self, name: &str) -> Option<&CommandEntry> {
        self.commands.get(name)
    }

    /// List available commands as an iterator of refs: (name, entry)
    pub fn list_commands(&self) -> impl Iterator<Item = (&str, &CommandEntry)> {
        self.commands.list()
    }

    /// Run a command by name with a set of args and a target campaign.
    /// Fails if the args do not match the command parameters shape.
    pub fn invoke_command(
        &self,
        name: &str,
        args: &serde_json::Value,
        campaign: &mut Campaign,
    ) -> CommandResult<serde_json::Value> {
        self.commands.invoke(name, args, campaign)
    }

    /// Start prompting the DM, streaming events incrementally.
    /// `PromptEvent::End` marks the end of the stream.
    pub async fn stream_prompt(&self, prompt: Prompt) -> Result<PromptStream> {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (persona, tool_cx) = self.prepare(&prompt, Some(cmd_tx))?;
        let input_text = prompt.input.to_string();
        let stream = self
            .backend
            .stream_prompt(
                persona,
                tool_cx,
                cmd_rx,
                &self.config,
                &input_text,
                &prompt.history,
            )
            .await;

        Ok(stream)
    }

    /// Start prompting the DM by just awaiting the end result without streaming.
    /// Bad UX; but useful for testing & experimentation
    pub async fn prompt(&self, prompt: Prompt) -> Result<PromptOutput> {
        let (persona, tool_cx) = self.prepare(&prompt, None)?;
        let input_text = prompt.input.to_string();
        self.backend
            .prompt(persona, tool_cx, &self.config, &input_text, &prompt.history)
            .await
    }

    fn prepare(
        &self,
        prompt: &Prompt,
        cmd_log_tx: Option<Sender<CommandLogEntry>>,
    ) -> Result<(PersonaRender, ToolContext)> {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", &prompt.campaign);
        let persona = prompt.input.persona().render(&self.tera, &tera_cx)?;
        let tool_cx = ToolContext::new(prompt.campaign.clone(), cmd_log_tx);
        Ok((persona, tool_cx))
    }
}
