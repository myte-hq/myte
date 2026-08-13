use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::command::{self, Command};
use rig_core::tool::{Tool, ToolCallExtensions};

use crate::prompt::CommandOutput;

#[derive(Debug, Clone)]
pub struct ToolContext {
    campaign: Arc<Mutex<Campaign>>,
    modified: Arc<AtomicBool>,
    cmd_log_tx: Option<Sender<CommandOutput>>,
}

impl ToolContext {
    pub fn new(campaign: Campaign, cmd_log_tx: Option<Sender<CommandOutput>>) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            modified: Arc::new(AtomicBool::new(false)),
            cmd_log_tx,
        }
    }

    pub fn run<T: Command>(&self, cmd: &T, args: T::Args) -> command::Result {
        let summary = cmd.summary(&args);
        let result = cmd.apply(args, &mut self.campaign.lock().unwrap());

        if let Ok(success) = &result
            && success.mutated
        {
            self.modified.store(true, Ordering::Relaxed);
        }

        if let Some(tx) = &self.cmd_log_tx {
            let log_entry = CommandOutput {
                name: T::NAME.to_string(),
                summary,
                success: result.is_ok(),
                mutated: if let Ok(success) = &result {
                    success.mutated
                } else {
                    false
                },
                message: match &result {
                    Ok(success) => success.message.clone(),
                    Err(error) => error.to_string(),
                },
            };
            let _ = tx.send(log_entry);
        }

        result
    }

    pub fn take_campaign_if_modified(&self) -> Option<Campaign> {
        self.modified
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

    type Error = CmdToolError;

    type Args = T::Args;

    type Output = command::Success;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        schemars::schema_for!(T::Args).into()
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
        cx.run(&self.inner, args).map_err(CmdToolError::from)
    }
}
