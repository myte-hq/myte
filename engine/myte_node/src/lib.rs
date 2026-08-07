use std::future::Future;
use std::sync::Arc;

use futures::StreamExt;
use futures::lock::Mutex;
use myte_core::campaign::Campaign;
use myte_dm::event_stream::EventStream;
use myte_dm::harness::{Prompt, PromptMode, PromptOutput};
use myte_dm::provider::ProviderChoice;
use myte_dm::transcript::{Block, Exchange, History};
use myte_dm::{config::Config, event_stream::StreamEvent, harness::Harness};
use napi::Error;
use napi::bindgen_prelude::AsyncGenerator;
use napi_derive::napi;

#[napi]
pub enum DmStreamEvent {
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ToolCallBegin {
        name: String,
    },
    ToolCallDelta {
        text: String,
    },
    ToolCallEnd {
        name: String,
        args: String,
    },
    OpLog {
        name: String,
        summary: String,
        success: bool,
        outcome: String,
    },
    EndError {
        error: String,
    },
    EndSuccess {
        new_messages: String,
        campaign: Option<String>,
        action: Option<String>,
    },
}

#[napi(object)]
pub struct DmPromptOutput {
    pub new_messages: String,
    pub campaign: Option<String>,
    pub action: Option<String>,
}

impl From<PromptOutput> for DmPromptOutput {
    fn from(
        PromptOutput {
            new_messages,
            campaign,
            action,
        }: PromptOutput,
    ) -> Self {
        DmPromptOutput {
            new_messages: serde_json::to_string(&new_messages)
                .expect("Unexpected serializer failure"),
            campaign: campaign
                .iter()
                .map(|campaign| {
                    serde_json::to_string(campaign).expect("Unexpected serializer failure")
                })
                .next(),
            action: action
                .iter()
                .map(|action| serde_json::to_string(action).expect("Unexpected serializer failure"))
                .next(),
        }
    }
}

impl From<StreamEvent> for DmStreamEvent {
    fn from(value: StreamEvent) -> Self {
        match value {
            StreamEvent::TextDelta { text } => DmStreamEvent::TextDelta { text },
            StreamEvent::ReasoningDelta { text } => DmStreamEvent::ReasoningDelta { text },
            StreamEvent::ToolCallBegin { name } => DmStreamEvent::ToolCallBegin { name },
            StreamEvent::ToolCallDelta { text } => DmStreamEvent::ToolCallDelta { text },
            StreamEvent::ToolCallEnd { name, args } => DmStreamEvent::ToolCallEnd { name, args },
            StreamEvent::OpLog { entry } => DmStreamEvent::OpLog {
                name: entry.name.to_string(),
                summary: entry.summary,
                success: entry.outcome.is_ok(),
                outcome: match entry.outcome {
                    Ok(success) => success.message,
                    Err(error) => error.to_string(),
                },
            },
            StreamEvent::End { result } => match result {
                Ok(output) => {
                    let DmPromptOutput {
                        new_messages,
                        campaign,
                        action,
                    } = DmPromptOutput::from(output);
                    DmStreamEvent::EndSuccess {
                        new_messages,
                        campaign,
                        action,
                    }
                }
                Err(error) => DmStreamEvent::EndError {
                    error: error.to_string(),
                },
            },
        }
    }
}

#[napi]
pub struct DmHarness {
    inner: Harness,
}

#[napi]
impl DmHarness {
    #[napi(constructor)]
    pub fn new(config: DmConfig) -> napi::Result<Self> {
        let inner = Harness::new(config.into()).map_err(|e| Error::from_reason(e.to_string()))?;
        Ok(Self { inner })
    }

    #[napi]
    pub async fn prompt(
        &self,
        history: &DmHistory,
        campaign: &DmCampaign,
        mode: DmPromptMode,
        input: String,
    ) -> napi::Result<DmPromptOutput> {
        let prompt = Prompt::new_borrowed(mode.into(), &input, &history.inner, &campaign.inner);
        self.inner
            .prompt(prompt)
            .await
            .map(DmPromptOutput::from)
            .map_err(|e| napi::Error::from_reason(e.to_string()))
    }

    #[napi]
    pub async fn prompt_streaming(
        &self,
        history: &DmHistory,
        campaign: &DmCampaign,
        mode: DmPromptMode,
        input: String,
    ) -> napi::Result<DmEventStream> {
        let prompt = Prompt::new_borrowed(mode.into(), &input, &history.inner, &campaign.inner);
        let stream = self
            .inner
            .stream_prompt(prompt)
            .await
            .map_err(|e| napi::Error::from_reason(e.to_string()))?;
        Ok(DmEventStream {
            stream: Arc::new(Mutex::new(stream)),
        })
    }

    #[napi]
    pub fn add_template(&mut self, name: String, content: String) {
        self.inner.add_template(&name, &content);
    }
}

#[napi(object, object_to_js = false)]
pub struct DmConfig {
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
    pub provider_choice: DmProviderChoice,
}

#[napi]
pub enum DmProviderChoice {
    Ollama,
    Copilot,
}

impl From<DmProviderChoice> for ProviderChoice {
    fn from(value: DmProviderChoice) -> Self {
        match value {
            DmProviderChoice::Ollama => ProviderChoice::Ollama,
            DmProviderChoice::Copilot => ProviderChoice::Copilot,
        }
    }
}

impl From<DmConfig> for Config {
    fn from(
        DmConfig {
            base_url,
            api_key,
            model_id,
            provider_choice,
        }: DmConfig,
    ) -> Self {
        Config {
            base_url,
            api_key,
            model_id,
            provider_choice: provider_choice.into(),
        }
    }
}

#[napi(async_iterator)]
pub struct DmEventStream {
    stream: Arc<Mutex<EventStream>>,
}

#[napi]
impl AsyncGenerator for DmEventStream {
    type Yield = DmStreamEvent;
    type Next = ();
    type Return = ();

    fn next(
        &mut self,
        _value: Option<Self::Next>,
    ) -> impl Future<Output = napi::Result<Option<Self::Yield>>> + Send + 'static {
        let stream = Arc::clone(&self.stream);
        async move {
            let mut guard = stream.lock().await;
            match guard.next().await {
                None => Ok(None),
                Some(ev) => Ok(Some(ev.into())),
            }
        }
    }
}

#[napi]
#[derive(Default)]
pub struct DmHistory {
    inner: History,
}

#[napi]
impl DmHistory {
    #[napi(constructor)]
    pub fn new() -> Self {
        DmHistory::default()
    }

    #[napi]
    pub fn from_json(json: String) -> napi::Result<Self> {
        let inner = serde_json::from_str(&json).map_err(|e| Error::from_reason(e.to_string()))?;
        Ok(DmHistory { inner })
    }

    #[napi]
    pub fn to_json(&self) -> napi::Result<String> {
        serde_json::to_string(&self.inner).map_err(|e| Error::from_reason(e.to_string()))
    }

    #[napi]
    pub fn transcript(&self) -> Vec<DmExchange> {
        self.inner
            .transcript()
            .into_iter()
            .map(DmExchange::from)
            .collect()
    }
}

#[napi]
pub enum DmBlock {
    Text { text: String },
    Reasoning { reasoning: String },
    ToolCall { name: String, args: String },
    Error { error: String },
}

#[napi(object)]
pub struct DmExchange {
    pub prompt: String,
    pub blocks: Vec<DmBlock>,
}

impl From<Block> for DmBlock {
    fn from(value: Block) -> Self {
        match value {
            Block::Text(text) => DmBlock::Text { text },
            Block::Reasoning(reasoning) => DmBlock::Reasoning { reasoning },
            Block::ToolCall { name, args } => DmBlock::ToolCall { name, args },
            Block::Error(error) => DmBlock::Error { error },
        }
    }
}

impl From<Exchange> for DmExchange {
    fn from(value: Exchange) -> Self {
        DmExchange {
            prompt: value.prompt,
            blocks: value.blocks.into_iter().map(DmBlock::from).collect(),
        }
    }
}

/// # Campaign
///
/// An opaque campaign object that can be read and written as JSON.
/// Carries the full state of a campaign; lore, story progress, metadata, as a snapshot.
/// Uses a command pattern to allow players or LLMs to modify the campaign while upholding game rules and state integrity.
#[napi]
#[derive(Default)]
pub struct DmCampaign {
    inner: Campaign,
}

#[napi]
impl DmCampaign {
    #[napi(constructor)]
    pub fn new() -> Self {
        DmCampaign::default()
    }

    #[napi]
    pub fn from_json(json: String) -> napi::Result<Self> {
        let inner = serde_json::from_str(&json).map_err(|e| Error::from_reason(e.to_string()))?;
        Ok(DmCampaign { inner })
    }

    #[napi]
    pub fn to_json(&self) -> napi::Result<String> {
        serde_json::to_string(&self.inner).map_err(|e| Error::from_reason(e.to_string()))
    }
}

/// Used to pick an orchestrator agent persona and thus determines what
/// workers and instructions are available to the LLM in this agent run.
#[napi]
pub enum DmPromptMode {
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

impl From<DmPromptMode> for PromptMode {
    fn from(value: DmPromptMode) -> Self {
        match value {
            DmPromptMode::Lore => PromptMode::Lore,
            DmPromptMode::Dungeon => PromptMode::Dungeon,
            DmPromptMode::Action => PromptMode::Action,
        }
    }
}
