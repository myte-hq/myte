use futures::channel::mpsc::UnboundedSender;
use myte_core::command::Command;

use crate::engine::{EngineEvent, EnginePromptEvent};
use crate::message::Message;
use crate::prompt::PromptContext;
use crate::tools::{CmdToolError, WorkerId};

/// Context held alive for the duration of the master agent's `rig` stream, for use in tool call context.
/// Wraps a [`PromptContext`] carrying even more context.
#[derive(Debug, Clone)]
pub struct ToolContext {
    prompt: PromptContext,
    /// Event sender used for (optional) worker agent streaming.
    /// NOTE: Must not outlive the master agent stream, otherwise the junction stream will stall.
    event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    /// The worker ID of the agent that owns this tool context.
    /// `None` for the master agent.
    current_worker_id: Option<WorkerId>,
}

impl ToolContext {
    pub fn new(
        prompt_cx: &PromptContext,
        event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    ) -> Self {
        Self {
            prompt: prompt_cx.clone(),
            event_tx,
            current_worker_id: None,
        }
    }

    pub fn with_worker_id(mut self, id: WorkerId) -> Self {
        self.current_worker_id = Some(id);
        self
    }

    pub fn current_worker_id(&self) -> Option<WorkerId> {
        self.current_worker_id
    }

    pub fn invoke<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<T::OutputData, CmdToolError> {
        let (result, log_entry) = self.prompt.invoke(cmd, args, self.current_worker_id);
        if let Some(tx) = &self.event_tx {
            let _ = tx.unbounded_send(EngineEvent::Command { log_entry }.into());
        }
        result.map_err(CmdToolError::from)
    }

    pub fn get_event_tx(&self) -> Option<&UnboundedSender<EnginePromptEvent>> {
        self.event_tx.as_ref()
    }

    pub fn add_worker_messages(&self, worker_id: WorkerId, messages: Vec<Message>) {
        self.prompt.add_worker_messages(worker_id, messages);
    }
}
