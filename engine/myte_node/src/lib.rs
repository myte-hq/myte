//! # Myte Dungeon Master
//!
//! This crate uses [`napi`] to provide the DM harness as a node plugin for use in backend.
//! TS types exported to `@myte/types` are used at boundaries whenever possible, so most
//! of the generated typescript functions have in fully typed objects in args and return types.
use std::future::Future;
use std::sync::Arc;

use futures::StreamExt;
use futures::lock::Mutex;
use myte_core::campaign::Campaign;
use myte_dm::prompt::{Prompt, PromptMode, PromptStream};
use myte_dm::transcript::Transcript;
use myte_dm::{config::Config, harness::Harness};
use napi::Error;
use napi::bindgen_prelude::AsyncGenerator;
use napi_derive::napi;
use serde::{Deserialize, Serialize};

/// Agent harness state; holds a connection to an LLM provider as well as engine-only config for a campaign session.
#[napi]
pub struct DmHarness {
    inner: Harness,
}

fn from_value<T: for<'de> Deserialize<'de>>(value: serde_json::Value) -> napi::Result<T> {
    serde_json::from_value(value).map_err(|err| napi::Error::from_reason(err.to_string()))
}

fn to_value<T: Serialize>(value: T) -> napi::Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|err| napi::Error::from_reason(err.to_string()))
}

#[napi]
impl DmHarness {
    #[napi(constructor)]
    pub fn new(#[napi(ts_arg_type = "Config")] config: serde_json::Value) -> napi::Result<Self> {
        let config: Config = from_value(config)?;
        let inner = Harness::new(config).map_err(|e| Error::from_reason(e.to_string()))?;
        Ok(Self { inner })
    }

    #[napi(ts_return_type = "Promise<PromptOutput>")]
    pub async fn prompt(
        &self,
        #[napi(ts_arg_type = "Transcript")] history: serde_json::Value,
        #[napi(ts_arg_type = "Campaign")] campaign: serde_json::Value,
        #[napi(ts_arg_type = "PromptMode")] mode: serde_json::Value,
        input: String,
    ) -> napi::Result<serde_json::Value> {
        let history: Transcript = from_value(history)?;
        let campaign: Campaign = from_value(campaign)?;
        let mode: PromptMode = from_value(mode)?;

        let prompt = Prompt::new(mode, &input, &history, &campaign);
        let output = self
            .inner
            .prompt(prompt)
            .await
            .map_err(|e| napi::Error::from_reason(e.to_string()))?;
        serde_json::to_value(output).map_err(|err| napi::Error::from_reason(err.to_string()))
    }

    /// Start prompting the DM, streaming events incrementally.
    /// The `{type: 'end', ..}` event marks the end of the stream.
    #[napi]
    pub async fn stream_prompt(
        &self,
        #[napi(ts_arg_type = "Transcript")] history: serde_json::Value,
        #[napi(ts_arg_type = "Campaign")] campaign: serde_json::Value,
        #[napi(ts_arg_type = "PromptMode")] mode: serde_json::Value,
        input: String,
    ) -> napi::Result<DmEventStream> {
        let history: Transcript = from_value(history)?;
        let campaign: Campaign = from_value(campaign)?;
        let mode: PromptMode = from_value(mode)?;

        let prompt = Prompt::new(mode, &input, &history, &campaign);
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

/// A stream of LLM and game engine output created by prompting the harness.
#[napi(async_iterator)]
pub struct DmEventStream {
    stream: Arc<Mutex<PromptStream>>,
}

#[napi]
impl AsyncGenerator for DmEventStream {
    type Yield = serde_json::Value;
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
                Some(ev) => Ok(Some(to_value(&ev)?)),
            }
        }
    }
}
