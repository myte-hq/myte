use futures::StreamExt;
use myte_core::campaign::Campaign;
use myte_core::ops::OpRegistry;
use rig_core::prelude::{StreamingChat, StreamingPrompt};
use rig_core::providers::ollama;
use rig_core::tool::ToolCallExtensions;
use tera::Tera;

use crate::Result;
use crate::acting::{CharacterAction, PlayerAction};
use crate::config::Config;
use crate::event_stream::EventStream;
use crate::persona::{Persona, masters};
use crate::tools::ToolContext;
use crate::transcript::History;

/// Agent harness state; holds a connection
/// to an LLM provider as well as engine-only
/// config for a campaign session.
pub struct Harness {
    client: ollama::Client,
    config: Config,
    tera: Tera,
    ops: OpRegistry,
}

pub type PromptResult = std::result::Result<PromptOutput, crate::Error>;

pub struct PromptOutput {
    pub new_messages: History,
    pub campaign: Option<Box<Campaign>>,
    pub action: Option<CharacterAction>,
}

/// Used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run.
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
        let client = ollama::Client::builder()
            .base_url(config.base_url.as_str())
            .api_key(config.api_key.as_str())
            .build()?;

        Ok(Harness {
            config,
            client,
            tera: Tera::new(),
            ops: OpRegistry::default(),
        })
    }

    /// Insert (or replace) a template in the agent context templating engine.
    pub fn add_template(&mut self, name: &str, content: &str) {
        self.tera.add_raw_template(name, content).unwrap();
    }

    pub async fn stream_prompt(
        &self,
        mode: PromptMode,
        input: &str,
        history: &History,
        campaign: &Campaign,
    ) -> EventStream {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", campaign);

        let agent = mode
            .persona()
            .build_agent(&self.client, &self.config, &self.tera, &tera_cx)
            .unwrap();

        let cx = ToolContext::new(campaign.clone());
        let stream = agent
            .stream_prompt(input)
            .history(history.messages.clone())
            .max_turns(10)
            .tool_extensions({
                let mut exts = ToolCallExtensions::new();
                exts.insert(cx.clone());
                exts
            })
            .await;

        Box::pin(stream.filter_map(move |item| {
            let cx = cx.clone();
            async move { crate::event_stream::map_to_event(item, &cx) }
        }))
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
