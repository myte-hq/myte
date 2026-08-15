use std::collections::HashMap;
use std::result::Result as StdResult;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::{Campaign, RenameCampaign};

pub struct CampaignGuard<'a> {
    inner: &'a mut Campaign,
    dirty: bool,
}

impl<'a> CampaignGuard<'a> {
    pub fn new(campaign: &'a mut Campaign) -> Self {
        Self {
            inner: campaign,
            dirty: false,
        }
    }

    pub fn get(&self) -> &Campaign {
        self.inner
    }

    pub fn get_mut(&mut self) -> &mut Campaign {
        self.dirty = true;
        self.inner
    }

    pub fn mutated(&self) -> bool {
        self.dirty
    }
}

/// Represents a named function that can be applied to a campaign by the DM (as agent tools) or by users (via registry).
pub trait Command: Send + Sync + 'static {
    type Args: for<'de> Deserialize<'de> + Serialize + schemars::JsonSchema + Send + Sync + 'static;
    const NAME: &'static str;

    fn description(&self) -> String;
    fn parameters(&self) -> schemars::Schema {
        schemars::schema_for!(Self::Args)
    }
    fn icon(&self) -> &'static str;
    fn summary(&self, args: &Self::Args) -> String;
    fn run(&self, args: Self::Args, campaign: &mut CampaignGuard<'_>) -> Result;
}

/// A type-erased version of command with the argument shape hidden; args are deserialized from JSON
pub trait ErasedCommand: Send + Sync + 'static {
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error>;
    fn run(&self, args: &serde_json::Value, campaign: &mut CampaignGuard<'_>) -> Result;
}

// Implementing this trait for all types implementing Command allows
// any command to appear in a generic commandlist, e.g. `Vec<dyn ErasedCommand>`

impl<T: Command> ErasedCommand for T {
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error> {
        let args = parse_args_or_fail::<T>(args)?;
        Ok(T::summary(self, &args))
    }

    fn run(&self, args: &serde_json::Value, campaign: &mut CampaignGuard<'_>) -> Result {
        let args = parse_args_or_fail::<T>(args)?;
        T::run(self, args, campaign)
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
    registry: HashMap<String, CommandEntry>,
}

/// Registry entry for a campaign command.
/// Use `run()` to execute against a campaign.
/// Will reject any invalid args - see the parameters schema.
#[derive(Serialize, TS)]
pub struct CommandEntry {
    pub icon: String,
    pub description: String,
    pub parameters: serde_json::Value,
    #[serde(skip)]
    handler: Box<dyn ErasedCommand>,
}

impl CommandEntry {
    /// Run this command on a campaign with args expressed as json.
    /// Rejects invalid args with an error, otherwise runs the command and returns its result.
    pub fn run(&self, args: &serde_json::Value, campaign: &mut Campaign) -> Result {
        let snapshot = campaign.clone();
        let mut guard = CampaignGuard::new(campaign);
        let result = self.handler.run(args, &mut guard);

        if result.is_err() {
            // Restore campaign on error
            *campaign = snapshot;
        }

        result
    }
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new_default()
    }
}

impl CommandRegistry {
    /// New registry pre-populated with all relevant in-house commands.
    /// Use `register()` to extend the registry with custom commands
    pub fn new_default() -> Self {
        let mut lib = Self::new_empty();
        lib.register(RenameCampaign);
        lib
    }

    /// New registry with no commands.
    pub fn new_empty() -> Self {
        CommandRegistry {
            registry: HashMap::new(),
        }
    }

    /// Register a type implementing Command.
    /// Usually unit structs, or with state for having varations of the same command
    pub fn register<T>(&mut self, cmd: T)
    where
        T: Command,
    {
        self.registry.insert(
            T::NAME.to_string(),
            CommandEntry {
                // Anything not touching args can be stored in the registry so the erased trait stays lean.
                description: cmd.description(),
                icon: cmd.icon().to_string(),
                parameters: cmd.parameters().into(),
                // Coerce to `dyn ErasedCommand`
                handler: Box::new(cmd),
            },
        );
    }

    /// Get a command by name if it exists (snake_case)
    pub fn get(&self, name: &str) -> Option<&CommandEntry> {
        self.registry.get(name)
    }

    /// List available commands as an iterator of refs: (name, entry)
    pub fn list(&self) -> impl Iterator<Item = (&str, &CommandEntry)> {
        self.registry.iter().map(|(k, v)| (String::as_str(k), v))
    }

    /// Run a command by name with a set of args and a target campaign.
    /// Fails if the args do not match the command parameters shape.
    pub fn run(&self, name: &str, args: &serde_json::Value, campaign: &mut Campaign) -> Result {
        self.get(name)
            .ok_or_else(|| Error::Unknown(name.to_string()))?
            .run(args, campaign)
    }
}

/// Errors that can be caused when running a campaign command.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("Unknown command '{0}'.")]
    Unknown(String),
    #[error("Invalid args for command '{name}' ({reason}).")]
    InvalidArgs { name: String, reason: String },
}

#[derive(Debug, Clone, Serialize)]
pub struct Success {
    pub message: String,
}

pub type Result = std::result::Result<Success, Error>;
