use std::borrow::Cow;

use myte_core::campaign::Campaign;
use myte_core::ops::OpRegistry;
use rig_core::agent::PromptResponse;
use serde::{Deserialize, Serialize};
use std::sync::mpsc::Sender;
use tera::Tera;

use crate::Result;
use crate::acting::CharacterAction;
use crate::config::Config;
use crate::event_stream::EventStream;
use crate::persona::{Persona, PersonaRender, masters};
use crate::provider::ProviderBackend;
use crate::tools::ToolContext;
use crate::transcript::Transcript;

/// Agent harness state; holds a connection
/// to an LLM provider as well as engine-only
/// config for a campaign session.
pub struct Harness {
    backend: ProviderBackend,
    config: Config,
    tera: Tera,
    ops: OpRegistry,
}

pub type PromptResult = std::result::Result<PromptOutput, crate::Error>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptOutput {
    pub new_messages: Transcript,
    pub campaign: Option<Box<Campaign>>,
    pub action: Option<CharacterAction>,
}

/// Config object for a single prompt that either
/// borrows or owns its contents
pub struct Prompt<'a> {
    mode: PromptMode,
    input: Cow<'a, str>,
    history: Cow<'a, Transcript>,
    campaign: Cow<'a, Campaign>,
}

impl<'a> Prompt<'a> {
    pub fn new_owned(
        mode: PromptMode,
        input: String,
        history: Transcript,
        campaign: Campaign,
    ) -> Self {
        Self {
            mode,
            input: input.into(),
            history: Cow::Owned(history),
            campaign: Cow::Owned(campaign),
        }
    }

    pub fn new_borrowed(
        mode: PromptMode,
        input: &'a str,
        history: &'a Transcript,
        campaign: &'a Campaign,
    ) -> Self {
        Self {
            mode,
            input: input.into(),
            history: Cow::Borrowed(history),
            campaign: Cow::Borrowed(campaign),
        }
    }

    pub fn mode(&self) -> PromptMode {
        self.mode
    }

    pub fn input(&self) -> &str {
        self.input.as_ref()
    }

    pub fn history(&self) -> &Transcript {
        self.history.as_ref()
    }

    pub fn campaign(&self) -> &Campaign {
        self.campaign.as_ref()
    }
}

/// Used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run.
#[derive(Clone, Copy)]
pub enum PromptMode {
    /// Use the loremaster assistant to edit campaign; does not advance the story
    /// (no gameplay driving tools; worldbuilding assistant framework)
    Lore,

    /// Open table discussion with the main intent of committing a player action for the current turn
    /// (read-only tools + commit action; judge and helper (what *can* you do?))
    Action,

    /// Assumes the input to be a valid player action for a designated character; resolves a player turn with the dungeon master
    /// (full DM toolkit; allowed to edit campaign and story; extensive game engine knowledge)
    Dungeon,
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

    pub async fn stream_prompt(&self, prompt: Prompt<'_>) -> Result<EventStream> {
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
        op_log_tx: Option<Sender<OpLogEntry>>,
    ) -> Result<(PersonaRender, ToolContext)> {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", prompt.campaign());
        let persona = prompt.mode().persona().render(&self.tera, &tera_cx)?;
        let tool_cx = ToolContext::new(prompt.campaign().clone(), op_log_tx);
        Ok((persona, tool_cx))
    }
}

impl PromptMode {
    pub fn persona(&self) -> Persona {
        match self {
            PromptMode::Lore => masters::lore_assistant(),
            PromptMode::Action => masters::action_assistant(),
            PromptMode::Dungeon => masters::dungeon_master(),
        }
    }
}

pub fn extract_prompt_output(fin: PromptResponse, tool_context: &ToolContext) -> PromptOutput {
    let campaign = tool_context.take_campaign_if_modified();
    PromptOutput {
        new_messages: Transcript::from(fin.messages.unwrap_or_default()),
        campaign: campaign.map(Box::new),
        action: None, // TODO
    }
}

pub struct OpLogEntry {
    pub name: &'static str,
    pub summary: String,
    pub outcome: myte_core::ops::Result,
}
