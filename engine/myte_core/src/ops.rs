use std::collections::HashMap;
use std::fmt::Display;
use std::result::Result as StdResult;

use serde::{Deserialize, Serialize};

use crate::campaign::{Campaign, RenameCampaign};

pub trait CampaignOp: Send + Sync + 'static {
    type Args: for<'de> Deserialize<'de> + Serialize + schemars::JsonSchema + Send + Sync + 'static;
    const NAME: &'static str;

    fn description(&self) -> String;
    fn summary(&self, args: &Self::Args) -> String;
    fn apply(&self, args: Self::Args, campaign: &mut Campaign) -> Result;
}

pub trait ErasedOp: Send + Sync + 'static {
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error>;
    fn apply(&self, args: &serde_json::Value, campaign: &mut Campaign) -> Result;
}

impl<T: CampaignOp> ErasedOp for T {
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error> {
        let args = parse_args_or_fail::<T>(args)?;
        Ok(T::summary(self, &args))
    }

    fn apply(&self, args: &serde_json::Value, campaign: &mut Campaign) -> Result {
        let args = parse_args_or_fail::<T>(args)?;
        T::apply(self, args, campaign)
    }
}

fn parse_args_or_fail<T>(args: &serde_json::Value) -> std::result::Result<T::Args, Error>
where
    T: CampaignOp,
{
    T::Args::deserialize(args).map_err(|e| Error::InvalidArgs {
        name: T::NAME.to_string(),
        reason: e.to_string(),
    })
}

/// Campaign operation registry
pub struct OpRegistry {
    registry: HashMap<String, OpRegistryEntry>,
}

struct OpRegistryEntry {
    description: String,
    args_schema: schemars::Schema,
    handler: Box<dyn ErasedOp>,
}

impl Default for OpRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl OpRegistry {
    /// New registry pre-populated with all relevant in-house ops.
    /// Use `register()` to extend the registry with custom commands
    pub fn new() -> Self {
        let mut lib = OpRegistry {
            registry: HashMap::new(),
        };

        lib.register(RenameCampaign);

        lib
    }

    pub fn register<T>(&mut self, op: T)
    where
        T: CampaignOp,
    {
        self.registry.insert(
            T::NAME.to_string(),
            OpRegistryEntry {
                description: op.description(),
                args_schema: schemars::schema_for!(T::Args),
                handler: Box::new(op),
            },
        );
    }

    pub fn run(&self, name: &str, args: &serde_json::Value, campaign: &mut Campaign) -> Result {
        let op = self
            .registry
            .get(name)
            .ok_or_else(|| Error::Unknown(name.to_string()))?;
        op.handler.apply(args, campaign)
    }

    pub fn description(&self, name: &str) -> Option<&str> {
        self.registry.get(name).map(|f| f.description.as_str())
    }

    pub fn args(&self, name: &str) -> Option<&schemars::Schema> {
        self.registry.get(name).map(|f| &f.args_schema)
    }

    pub fn list_names(&self) -> impl Iterator<Item = &str> {
        self.registry.keys().map(String::as_str)
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    #[error("Unknown operation '{0}'.")]
    Unknown(String),
    #[error("Invalid args for operation '{name}' ({reason}).")]
    InvalidArgs { name: String, reason: String },
}

#[derive(Serialize, bon::Builder)]
pub struct Outcome {
    #[builder(default = false)]
    mutated: bool,
    #[builder(into)]
    icon: String,
    #[builder(into)]
    message: String,
}

pub type Result = std::result::Result<Outcome, Error>;

impl Display for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.icon, self.message)
    }
}
