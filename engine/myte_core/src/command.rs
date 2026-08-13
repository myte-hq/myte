use std::collections::HashMap;
use std::result::Result as StdResult;

use serde::{Deserialize, Serialize};

use crate::campaign::{Campaign, RenameCampaign};

/// Represents a named function that can be applied to a campaign by the DM (as agent tools) or by users (via registry).
pub trait Command: Send + Sync + 'static {
    type Args: for<'de> Deserialize<'de> + Serialize + schemars::JsonSchema + Send + Sync + 'static;
    const NAME: &'static str;

    fn description(&self) -> String;
    fn icon(&self) -> &'static str;
    fn summary(&self, args: &Self::Args) -> String;
    fn apply(&self, args: Self::Args, campaign: &mut Campaign) -> Result;
}

/// A type-erased version of command with the argument shape hidden; args are deserialized from JSON
pub trait ErasedCommand: Send + Sync + 'static {
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error>;
    fn apply(&self, args: &serde_json::Value, campaign: &mut Campaign) -> Result;
}

// Implementing this trait for all types implementing Command allows
// any command to appear in a generic commandlist, e.g. `Vec<dyn ErasedCommand>`

impl<T: Command> ErasedCommand for T {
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
    T: Command,
{
    T::Args::deserialize(args).map_err(|e| Error::InvalidArgs {
        name: T::NAME.to_string(),
        reason: e.to_string(),
    })
}

/// Stores a known set of campaign commands.
pub struct CommandRegistry {
    registry: HashMap<String, CmdRegEntry>,
}

struct CmdRegEntry {
    description: String,
    args_schema: schemars::Schema,
    handler: Box<dyn ErasedCommand>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandRegistry {
    /// New registry pre-populated with all relevant in-house commands.
    /// Use `register()` to extend the registry with custom commands
    pub fn new() -> Self {
        let mut lib = CommandRegistry {
            registry: HashMap::new(),
        };

        lib.register(RenameCampaign);

        lib
    }

    pub fn register<T>(&mut self, cmd: T)
    where
        T: Command,
    {
        self.registry.insert(
            T::NAME.to_string(),
            CmdRegEntry {
                description: cmd.description(),
                args_schema: schemars::schema_for!(T::Args),
                handler: Box::new(cmd),
            },
        );
    }

    pub fn run(&self, name: &str, args: &serde_json::Value, campaign: &mut Campaign) -> Result {
        let cmd = self
            .registry
            .get(name)
            .ok_or_else(|| Error::Unknown(name.to_string()))?;
        cmd.handler.apply(args, campaign)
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
    #[error("Unknown command '{0}'.")]
    Unknown(String),
    #[error("Invalid args for command '{name}' ({reason}).")]
    InvalidArgs { name: String, reason: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Success {
    pub mutated: bool,
    pub message: String,
}

pub type Result = std::result::Result<Success, Error>;
