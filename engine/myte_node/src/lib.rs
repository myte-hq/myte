//! This crate uses [`mod@napi`] to provide the DM harness as a node plugin for use in backend.
//! TS types exported to `@myte/shared` are used at boundaries whenever possible, so most
//! of the generated typescript functions have in fully typed objects in args and return types.
use std::future::Future;
use std::sync::Arc;

use futures::StreamExt;
use futures::lock::Mutex;
use futures::stream::{AbortHandle, Abortable};
use myte_core::campaign::Campaign;
use myte_dm::harness::{EventStream, HarnessError, Interrupt, InterruptHandle};
use myte_dm::message::Message;
use myte_dm::prompt::PromptInput;
use myte_dm::{config::Config, harness::Harness};
use napi::bindgen_prelude::AsyncGenerator;
use napi_derive::napi;
use serde::{Deserialize, Serialize};

/// Harness instance; holds a connection to an LLM provider and various harness configuration.
///
/// **Use cases**:
/// - For a single provider setup, just setup a singleton instance once and re-use it.
/// - For multi provider or users supplying their own provider, use multiple instances, e.g. one per session.
/// - Unique instances can also be used to have unique context templates loaded per-session.
#[napi]
pub struct MyteHarness {
    inner: Harness,
}

fn from_value<T: for<'de> Deserialize<'de>>(value: serde_json::Value) -> napi::Result<T> {
    serde_json::from_value(value).map_err(|err| napi::Error::from_reason(err.to_string()))
}

fn to_value<T: Serialize>(value: T) -> napi::Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|err| napi::Error::from_reason(err.to_string()))
}

/// An input error becomes a JS error with the code `InvalidArg`: the client sent a reply
/// that the `Awaiting` does not accept. Other errors get `GenericFailure`.
fn harness_error(error: HarnessError) -> napi::Error {
    let status = match error {
        HarnessError::Input(_) => napi::Status::InvalidArg,
        _ => napi::Status::GenericFailure,
    };
    napi::Error::new(status, error.to_string())
}

#[napi]
impl MyteHarness {
    /// Create the harness from a JS `Config` object (see the `@myte/shared` types).
    #[napi(constructor)]
    pub fn new(#[napi(ts_arg_type = "Config")] config: serde_json::Value) -> napi::Result<Self> {
        let config: Config = from_value(config)?;
        let inner = Harness::new(config).map_err(harness_error)?;
        Ok(Self { inner })
    }

    /// Prompt the DM, awaiting only the final `PromptOutput`.
    /// For interactive use, prefer `streamPrompt`, which streams events incrementally.
    #[napi(ts_return_type = "Promise<PromptOutput>")]
    pub async fn prompt(
        &self,
        #[napi(ts_arg_type = "PromptInput")] input: serde_json::Value,
    ) -> napi::Result<serde_json::Value> {
        let input: PromptInput = from_value(input)?;
        let output = self.inner.prompt(input).await.map_err(harness_error)?;
        to_value(output)
    }

    /// Start prompting the DM, streaming events incrementally.
    /// The `{type: 'end', ..}` event marks the end of the stream.
    #[napi]
    pub async fn stream_prompt(
        &self,
        #[napi(ts_arg_type = "PromptInput")] input: serde_json::Value,
    ) -> napi::Result<MyteStream> {
        let input: PromptInput = from_value(input)?;
        let interrupt = Interrupt::new();
        let interrupt_handle = interrupt.handle();
        let stream = self
            .inner
            .stream_prompt(input, interrupt)
            .await
            .map_err(harness_error)?;

        let (cancel, registration) = AbortHandle::new_pair();
        Ok(MyteStream {
            stream: Arc::new(Mutex::new(Some(Abortable::new(stream, registration)))),
            cancel,
            interrupt: interrupt_handle,
        })
    }

    /// Insert (or replace) an LLM context template.
    /// All templates must be registered before prompting.
    #[napi]
    pub fn add_template(&mut self, name: String, content: String) {
        self.inner.add_template(&name, &content);
    }

    // TODO: List templates
    // TODO: Call, list and describe commands using the registry
}

/// A stream of LLM and harness output created by prompting the harness.
#[napi(async_iterator)]
pub struct MyteStream {
    // The provider connection closes only when the stream drops, so `next` drops it at the end.
    stream: Arc<Mutex<Option<Abortable<EventStream>>>>,
    // Outside the stream mutex: `next` holds that lock while it waits for an event.
    cancel: AbortHandle,
    interrupt: InterruptHandle,
}

#[napi]
impl AsyncGenerator for MyteStream {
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
            let Some(harness_stream) = guard.as_mut() else {
                return Ok(None);
            };
            // A cancel ends the abortable stream, also while this waits for an event.
            let out = match harness_stream.next().await {
                Some(event) => Some(to_value(&event)?),
                None => None,
            };
            if out.is_none() {
                *guard = None;
            }
            Ok(out)
        }
    }
}

#[napi]
impl MyteStream {
    /// Stop the round and keep its work. Unlike `cancel`, keep reading the stream:
    /// it ends with an `end` event that carries the interrupted round.
    /// Does nothing after the `end` event.
    #[napi]
    pub fn interrupt(&self) {
        self.interrupt.interrupt();
    }

    /// Drop the round. The stream ends with no `end` event.
    #[napi]
    pub fn cancel(&self) {
        self.cancel.abort();
    }
}

#[napi(ts_return_type = "Campaign")]
/// Build a campaign object using default values.
pub fn build_default_campaign() -> napi::Result<serde_json::Value> {
    to_value(Campaign::default())
}

#[napi(ts_return_type = "string")]
/// The context of a kickoff, built from the chat of a checkpoint: the text of the last
/// assistant message. See the checkpoints chapter of `myte_dm::session`.
pub fn kickoff_context(
    #[napi(ts_arg_type = "Message[]")] chat: serde_json::Value,
) -> napi::Result<String> {
    let chat: Vec<Message> = from_value(chat)?;
    Ok(myte_dm::session::kickoff_context(&chat))
}
