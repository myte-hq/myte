use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use myte_core::campaign::Campaign;
use myte_core::ops::{self, CampaignOp};
use rig_core::tool::{Tool, ToolCallExtensions};

#[derive(Debug, Clone)]
pub struct ToolContext {
    campaign: Arc<Mutex<Campaign>>,
    modified: Arc<AtomicBool>,
}

impl ToolContext {
    pub fn new(campaign: Campaign) -> Self {
        Self {
            campaign: Arc::new(Mutex::new(campaign)),
            modified: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn apply_op<C: CampaignOp>(&self, command: &C, args: C::Args) -> ops::Result {
        self.modified.store(true, Ordering::Relaxed);
        command.apply(args, &mut self.campaign.lock().unwrap())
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

    type Output = ops::Outcome;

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
