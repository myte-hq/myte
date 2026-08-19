use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::{self, Command};
use rig_core::tool::{Tool, ToolCallExtensions};
use serde::Serialize;

use crate::prompt::CommandLogEntry;

#[derive(Debug, Clone)]
pub struct ToolContext {
    campaign: Arc<Mutex<Campaign>>,
    mutated: Arc<AtomicBool>,
    cmd_log_tx: Option<Sender<CommandLogEntry>>,
}

#[derive(Serialize)]
pub struct CmdToolOutput<T> {
    data: T,
    message: String,
}

impl ToolContext {
    pub fn new(campaign: Campaign, cmd_log_tx: Option<Sender<CommandLogEntry>>) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            mutated: Arc::new(AtomicBool::new(false)),
            cmd_log_tx,
        }
    }

    pub fn invoke<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
    ) -> Result<CmdToolOutput<T::OutputData>, CmdToolError> {
        let summary = cmd.summary(&args);
        let mut lock = self.campaign.lock().unwrap();

        let (result, mutation) = match cmd.invoke(args, &lock) {
            Ok(output) => (
                Ok(CmdToolOutput {
                    data: output.data,
                    message: output.message,
                }),
                output.mutation,
            ),
            Err(error) => (Err(CmdToolError::CommandFailed(error)), None),
        };

        let mutated = if let Some(mutation) = mutation {
            mutation.apply(&mut lock);
            self.mutated.store(true, Ordering::Relaxed);
            true
        } else {
            false
        };

        if let Some(tx) = &self.cmd_log_tx {
            let log_entry = CommandLogEntry {
                name: T::NAME.to_string(),
                summary,
                success: result.is_ok(),
                mutated,
                message: match &result {
                    Ok(output) => output.message.clone(),
                    Err(error) => error.to_string(),
                },
                data: if let Ok(output) = &result
                    && let Ok(json) = serde_json::to_value(&output.data)
                {
                    Some(json)
                } else {
                    None
                },
            };
            let _ = tx.send(log_entry);
        }

        result
    }

    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.mutated
            .load(Ordering::Relaxed)
            .then(|| self.campaign.lock().unwrap().clone())
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum CmdToolError {
    #[error("Missing DM tool context")]
    MissingToolContext,
    #[error("{0}")]
    CommandFailed(#[from] command::Error),
}

#[derive(Default)]
pub struct CmdTool<T> {
    inner: T,
}

impl<T> CmdTool<T> {
    pub fn new(cmd: T) -> Self {
        Self { inner: cmd }
    }
}

impl<T: Command> Tool for CmdTool<T> {
    const NAME: &'static str = T::NAME;

    type Output = CmdToolOutput<T::OutputData>;
    type Error = CmdToolError;
    type Args = T::Args;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        self.inner.parameters().into()
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(CmdToolError::MissingToolContext)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        let cx: &ToolContext = extensions.get().ok_or(CmdToolError::MissingToolContext)?;
        cx.invoke(&self.inner, args)
    }
}
