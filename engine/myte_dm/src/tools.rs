use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::ops::{self, CampaignOp};
use rig_core::tool::{Tool, ToolCallExtensions};

use crate::prompt::OperationReport;

#[derive(Debug, Clone)]
pub struct ToolContext {
    campaign: Arc<Mutex<Campaign>>,
    modified: Arc<AtomicBool>,
    op_log_tx: Option<Sender<OperationReport>>,
}

impl ToolContext {
    pub fn new(campaign: Campaign, op_log_tx: Option<Sender<OperationReport>>) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            modified: Arc::new(AtomicBool::new(false)),
            op_log_tx,
        }
    }

    pub fn apply_op<T: CampaignOp>(&self, op: &T, args: T::Args) -> ops::Result {
        let summary = op.summary(&args);
        let result = op.apply(args, &mut self.campaign.lock().unwrap());

        if let Ok(success) = &result
            && success.mutated
        {
            self.modified.store(true, Ordering::Relaxed);
        }

        if let Some(tx) = &self.op_log_tx {
            let log_entry = OperationReport {
                name: T::NAME.to_string(),
                summary,
                success: result.is_ok(),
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
pub enum OpToolError {
    #[error("Missing DM tool context")]
    MissingToolContext,
    #[error("{0}")]
    Command(#[from] ops::Error),
}

#[derive(Default)]
pub struct OpTool<T> {
    inner: T,
}

impl<T> OpTool<T> {
    pub fn new(op: T) -> Self {
        Self { inner: op }
    }
}

impl<T: CampaignOp> Tool for OpTool<T> {
    const NAME: &'static str = T::NAME;

    type Error = OpToolError;

    type Args = T::Args;

    type Output = ops::Success;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        schemars::schema_for!(T::Args).into()
    }

    async fn call(&self, _: Self::Args) -> Result<Self::Output, Self::Error> {
        Err(OpToolError::MissingToolContext)
    }

    async fn call_with_extensions(
        &self,
        args: Self::Args,
        extensions: &ToolCallExtensions,
    ) -> Result<Self::Output, Self::Error> {
        let cx: &ToolContext = extensions.get().ok_or(OpToolError::MissingToolContext)?;
        cx.apply_op(&self.inner, args).map_err(OpToolError::from)
    }
}
