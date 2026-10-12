//! This crate uses [`mod@napi`] to provide the DM harness as a node plugin for use in backend.
//! TS types exported to `@myte/shared` are used at boundaries whenever possible, so most
//! of the generated typescript functions have in fully typed objects in args and return types.
use std::future::Future;
use std::sync::Arc;

use futures::channel::oneshot;
use futures::future::Shared;
use futures::lock::Mutex;
use futures::{FutureExt, StreamExt, pin_mut, select};
use myte_core::campaign::Campaign;
use myte_dm::harness::{EventStream, Interrupt, InterruptHandle};
use myte_dm::prompt::PromptInput;
use myte_dm::{config::Config, harness::Harness};
use napi::Error;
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

#[napi]
impl MyteHarness {
    /// Create the harness from a JS `Config` object (see the `@myte/shared` types).
    #[napi(constructor)]
    pub fn new(#[napi(ts_arg_type = "Config")] config: serde_json::Value) -> napi::Result<Self> {
        let config: Config = from_value(config)?;
        let inner = Harness::new(config).map_err(|e| Error::from_reason(e.to_string()))?;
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
        let output = self
            .inner
            .prompt(input)
            .await
            .map_err(|e| napi::Error::from_reason(e.to_string()))?;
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
            .map_err(|e| napi::Error::from_reason(e.to_string()))?;

        let (tx, rx) = oneshot::channel::<()>();
        Ok(MyteStream {
            stream: Arc::new(Mutex::new(Some(stream))),
            cancel_tx: std::sync::Mutex::new(Some(tx)),
            cancelled: rx.shared(),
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
    // NOTE: The inner steam is an `Option` because the provider connection is only closed on drop.
    stream: Arc<Mutex<Option<EventStream>>>,
    cancel_tx: std::sync::Mutex<Option<oneshot::Sender<()>>>,
    cancelled: Shared<oneshot::Receiver<()>>,
    // Outside the stream mutex: `next` holds that lock while it waits for an event.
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
        let cancelled = self.cancelled.clone();

        async move {
            // Fail fast if cancelled; don't even try to poll more events.
            if cancelled.peek().is_some() {
                return Ok(None);
            }

            let mut guard = stream.lock().await;
            let Some(harness_stream) = guard.as_mut() else {
                return Ok(None);
            };

            let out = {
                // Race the harness stream against the cancel signal
                let next_poll = harness_stream.next().fuse();
                let cancel_wait = cancelled.clone().fuse();
                pin_mut!(next_poll, cancel_wait);
                select! {
                    value = next_poll => match value {
                        Some(ev) => Some(to_value(&ev)?),
                        None => None
                    },
                    _sig = cancel_wait => None
                }
            };

            // If cancelled, drop the stream and thus the provider connection.
            if cancelled.peek().is_some() || out.is_none() {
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
        if let Some(tx) = self.cancel_tx.lock().unwrap().take() {
            drop(tx);
        }
    }
}

#[napi(ts_return_type = "Campaign")]
/// Build a campaign object using default values.
pub fn build_default_campaign() -> napi::Result<serde_json::Value> {
    to_value(Campaign::default())
}
