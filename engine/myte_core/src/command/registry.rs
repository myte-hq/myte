use std::collections::HashMap;

use serde_json::Value;
use ts_rs::TS;

use crate::Campaign;
use crate::command::Command;
use crate::document::Print;

/// Errors that can be caused when running a campaign command via registry.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum CommandError {
    /// No command with this name exists in the [`CommandRegistry`].
    #[error("Unknown command '{0}'.")]
    Unknown(String),
    /// The args failed to deserialize into the parameter shape of the command.
    #[error("Invalid args for command '{name}' ({reason}).")]
    InvalidArgs {
        /// Name of the command that received the args.
        name: String,
        /// Why the args are invalid.
        reason: String,
    },
    #[error("Command {name} failed: {source}")]
    Failed {
        /// Name of the command that produced the output.
        name: String,
        /// The type-erased source error produced by the command.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

/// A type-erased version of command with the argument shape hidden; args are deserialized from JSON
pub trait CommandDyn: Send + Sync + 'static {
    /// Unique command name in snake_case.
    fn name(&self) -> &'static str;
    /// Generate a summary for a command invocation, parsing args from JSON.
    /// Fails if the args do not match the parameter shape.
    fn summary(&self, args: &Value, campaign: &Campaign) -> Result<String, CommandError>;
    /// Invoke this command on a campaign, parsing args from JSON
    /// and serializing the output data to JSON.
    fn invoke(&self, args: &Value, campaign: &mut Campaign) -> Result<CommandOutput, CommandError>;
    fn mutates(&self) -> bool;
}

// Implementing this trait for all types implementing Command allows
// any command to appear in a generic commandlist, see `CommandEntry`

impl<T: Command> CommandDyn for T {
    fn name(&self) -> &'static str {
        T::CMD_NAME
    }

    fn summary(&self, args: &Value, campaign: &Campaign) -> Result<String, CommandError> {
        let args = parse_args_or_fail::<T>(args)?;
        Ok(T::summary(self, &args, campaign))
    }

    fn invoke(&self, args: &Value, campaign: &mut Campaign) -> Result<CommandOutput, CommandError> {
        let args = parse_args_or_fail::<T>(args)?;
        T::invoke(self, args, campaign)
            .map(|output| CommandOutput {
                message: output.to_markdown(),
            })
            .map_err(|err| CommandError::Failed {
                name: self.name().to_string(),
                source: Box::new(err),
            })
    }

    fn mutates(&self) -> bool {
        T::MUTATES
    }
}

fn parse_args_or_fail<T>(args: &Value) -> std::result::Result<T::Args, CommandError>
where
    T: Command,
{
    use serde::Deserialize;
    T::Args::deserialize(args).map_err(|e| CommandError::InvalidArgs {
        name: T::CMD_NAME.to_string(),
        reason: e.to_string(),
    })
}

/// Registry entry for a campaign command.
/// Use `run()` to execute against a campaign.
/// Will reject any invalid args - see the parameters schema.
#[derive(TS)]
#[ts(export_to = "core/")]
pub struct CommandEntry {
    /// Icon (emoji) shown in UI to represent this command.
    pub icon: String,
    /// General description of what this command does.
    pub description: String,
    /// JSON schema for the command arguments.
    /// See the provider caveats in [`Command::parameters`].
    pub parameters: Value,
    #[ts(skip)]
    handler: Box<dyn CommandDyn>,
}

/// Output of a command invoked through the registry.
pub struct CommandOutput {
    /// Markdown rendering of the command output.
    pub message: String,
}

impl CommandEntry {
    /// Invoke the inner command function, deserializes args
    pub fn invoke(
        &self,
        args: &Value,
        campaign: &mut Campaign,
    ) -> Result<CommandOutput, CommandError> {
        self.handler.invoke(args, campaign)
    }

    /// Summarize an invocation of the inner command, deserializes args
    pub fn summary(&self, args: &Value, campaign: &Campaign) -> Result<String, CommandError> {
        self.handler.summary(args, campaign)
    }

    /// True when the inner command changes the campaign.
    pub fn mutates(&self) -> bool {
        self.handler.mutates()
    }
}

/// Stores a known set of campaign commands.
pub struct CommandRegistry {
    registry: HashMap<String, CommandEntry>,
}

impl Default for CommandRegistry {
    fn default() -> Self {
        Self::new_with_all_commands()
    }
}

impl CommandRegistry {
    /// New registry pre-populated with all relevant in-house commands.
    /// Use `register()` to extend the registry with custom commands
    pub fn new_with_all_commands() -> Self {
        let mut lib = Self::new_empty();
        lib.register_group(crate::all_commands);
        lib
    }

    /// New registry with no commands.
    pub fn new_empty() -> Self {
        CommandRegistry {
            registry: HashMap::new(),
        }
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
    pub fn invoke(
        &self,
        name: &str,
        args: &Value,
        campaign: &mut Campaign,
    ) -> Result<CommandOutput, CommandError> {
        self.get(name)
            .ok_or_else(|| CommandError::Unknown(name.to_string()))?
            .invoke(args, campaign)
    }
}

/// Abstracts over command registry. Allows registering "groups" (functions visiting `Self` as `Register`, for example [`all_commands`](crate::all_commands))
/// Two use cases:
/// - Command Registry here
/// - DM persona builder in `myte_dm`
pub trait Register {
    /// Register a single command.
    fn register<C: Command>(&mut self, cmd: C);

    /// Register a group of commands via a visitor function, for example [`all_commands`](crate::all_commands)
    /// or [`crate::campaign::lore::commands`].
    fn register_group<F>(&mut self, group: F)
    where
        F: Fn(&mut Self),
    {
        group(self)
    }
}

impl Register for CommandRegistry {
    /// Register a type implementing Command.
    /// Usually unit structs, or with state for having varations of the same command
    fn register<C: Command>(&mut self, cmd: C) {
        self.registry.insert(
            C::CMD_NAME.to_string(),
            CommandEntry {
                // Anything not touching args can be stored in the registry so the erased trait stays lean.
                description: cmd.description(),
                icon: cmd.icon().to_string(),
                parameters: cmd.parameters().into(),
                // Coerce to `CommandDyn`
                handler: Box::new(cmd),
            },
        );
    }
}
