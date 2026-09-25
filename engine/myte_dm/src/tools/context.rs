//! Tool call context: the engine state handed to tools during an agent run.

use std::sync::Arc;

use futures::channel::mpsc::UnboundedSender;
use myte_core::command::Command;
use rig_core::agent::Agent;
use rig_core::client::CompletionClient;
use rig_core::tool::Tool;

use crate::engine::{EngineEvent, EnginePromptEvent};
use crate::message::Message;
use crate::persona::Persona;
use crate::prompt::PromptContext;
use crate::tools::{CmdToolError, WorkerId, WorkerTool};

/// Context held alive for the duration of the master agent's `rig` stream, for use in tool call context.
/// Wraps a [`PromptContext`] carrying even more context.
#[derive(Debug, Clone)]
pub struct ToolContext {
    prompt_cx: PromptContext,
    /// Event sender used for (optional) worker agent streaming.
    /// NOTE: Must not outlive the master agent stream, otherwise the junction stream will stall.
    event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    /// The worker ID of the agent that owns this tool context.
    /// `None` for the master agent.
    current_worker_id: Option<WorkerId>,
}

impl ToolContext {
    /// New tool context over a prompt context.
    /// Pass an event sender to enable worker streaming and command events.
    pub fn new(
        prompt_cx: &PromptContext,
        event_tx: Option<UnboundedSender<EnginePromptEvent>>,
    ) -> Self {
        Self {
            prompt_cx: prompt_cx.clone(),
            event_tx,
            current_worker_id: None,
        }
    }

    /// Return a copy of this context owned by the worker with the given id.
    pub fn with_worker_id(mut self, id: WorkerId) -> Self {
        self.current_worker_id = Some(id);
        self
    }

    /// Id of the worker agent that owns this context; `None` for the master agent.
    pub fn current_worker_id(&self) -> Option<&WorkerId> {
        self.current_worker_id.as_ref()
    }

    /// Invoke a campaign command against the prompt context, applying its mutation
    /// and logging it. Emits an [`EngineEvent::Command`] if an event sender is set.
    pub fn invoke_command<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<(String, T::Output), CmdToolError<T::Error>> {
        let (result, log_entry) =
            self.prompt_cx
                .invoke_command(cmd, args, self.current_worker_id.clone());
        let id = log_entry.cmd_id.clone();
        if let Some(tx) = &self.event_tx {
            let _ = tx.unbounded_send(EngineEvent::Command { log_entry }.into());
        }
        todo!()
        // result
        //     .map_err(|error| CmdToolError::CommandFailed {
        //         id: id.clone(),
        //         error,
        //     })
        // .map(|output| (id, output))
    }

    /// The event sender used for worker streaming and command events, if set.
    pub fn get_event_tx(&self) -> Option<&UnboundedSender<EnginePromptEvent>> {
        self.event_tx.as_ref()
    }

    /// Store the transcript of a finished worker agent in the prompt context.
    pub fn add_worker_messages(&self, worker_id: WorkerId, messages: Vec<Message>) {
        self.prompt_cx.add_worker_messages(worker_id, messages);
    }

    /// Build an agent from a persona builder, rendering its context templates
    /// against the current campaign in the prompt context.
    pub fn build_agent<C>(
        &self,
        client: Arc<C>,
        persona_builder: fn() -> Persona,
    ) -> Result<Agent<C::CompletionModel>, tera::Error>
    where
        C: CompletionClient,
        C::CompletionModel: 'static,
        WorkerTool<C>: Tool + 'static,
    {
        persona_builder().build_agent(client, &self.prompt_cx)
    }
}
