//! # Myte campaign's command pattern
//! The overall goal of the `command` module is to provide flexible a way to define game commands that can be
//! used by both agents and users. Here is a rough definition of what a command does:
//!
//! - Takes in arguments, in the form of a Rust type that can be parsed from JSON and expressed as a schema via `schemars`.
//! - Returns either an error ([`crate::command::Error`]) or an output struct ([`crate::command::Output`]) that contains:
//!     - Structured data that can be serialized to JSON, for agent-facing display and for programatic use.
//!     - A plain text message, for user-facing display
//!     - Optionally a **campaign mutation** - commands only have read access to the campaign data. If they
//!     need to modify it they will provide one of these. The caller is responsible for applying the mutation function to the campaign.
//!     This means commands cannot have side effects unless they are successful - the campaign mutations themselves are infallible.
//! - Provides different kinds of text representation for user interfaces - `NAME`, `description`, `icon`, `summary`.

use std::collections::HashMap;
use std::result::Result as StdResult;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::campaign::Campaign;

/// Register *all* commands.
pub fn all<T: Register>(reg: &mut T) {
    crate::meta::commands(reg)
}

/// Represents a named function that can be applied to a campaign by the DM (as agent tools) or by users (via registry).
pub trait Command: Send + Sync + 'static {
    type Args: for<'de> Deserialize<'de> + Serialize + schemars::JsonSchema + Send + Sync + 'static;
    type OutputData: Serialize + Send + Sync + 'static;

    const NAME: &'static str;

    /// General description for what this command does.
    fn description(&self) -> String;

    /// Generate a parameter schema for this command.
    ///
    /// # Tool call schema caveats
    /// Schemas that are consumed by LLM providers need careful consideration!
    /// Not all schema properties are supported by all providers,
    /// and our current common lowest denominator is Ollama.
    ///
    /// **These schema properties are fully supported**:
    /// - `type`
    /// - `anyOf`
    /// - `items`
    /// - `description`
    /// - `enum`
    /// - `properties`
    /// - `required`
    ///
    /// **These are potentially dropped and should not be relied on:**
    /// - `oneOf` - every tagged enum representation produces this - use untagged or another stategy.
    /// - `allOf` - `#[serde(flatten)]` fields generate this - so avoid flattening.
    /// - `format` - model sees only `type: "integer"` or `type: "number"` with no size hint.
    /// - `default` - `#[serde(default)]` still removes the field from `required`, but the actual
    ///   default value is **not visible to the model**, so **document defaults in doc comments**!
    /// - `prefixItems` - used for tuple types, so avoid tuples in args.
    /// - `title`
    /// - `const`
    /// - `additionalProperties` - used for modelling `HashMap` and `BTreeMap`, so avoid these.
    /// - **All conditional keywords** (`if` / `then` / `else` / `not`)
    /// - **All validation keywords** (`minimum`, `maximum`, `pattern` etc.)
    fn parameters(&self) -> schemars::Schema {
        // Inlining subschemas (`$ref` etc) is unsupported by Ollama and potentially more providers,
        // so disabling it for all schemas is a sensible default.
        let settings =
            schemars::generate::SchemaSettings::default().with(|s| s.inline_subschemas = true);
        settings
            .into_generator()
            .into_root_schema_for::<Self::Args>()
    }

    fn icon(&self) -> &'static str;

    /// Generate a summary for a command invocation using the given args.
    fn summary(&self, args: &Self::Args) -> String;

    /// Invoke this command on a campaign.
    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData>;
}

/// A type-erased version of command with the argument shape hidden; args are deserialized from JSON
pub trait CommandDyn: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error>;
    fn invoke(
        &self,
        args: &serde_json::Value,
        campaign: &Campaign,
    ) -> CommandResult<serde_json::Value>;
}

// Implementing this trait for all types implementing Command allows
// any command to appear in a generic commandlist, see `CommandEntry`

impl<T: Command> CommandDyn for T {
    fn name(&self) -> &'static str {
        T::NAME
    }

    fn summary(&self, args: &serde_json::Value) -> StdResult<String, Error> {
        let args = parse_args_or_fail::<T>(args)?;
        Ok(T::summary(self, &args))
    }

    fn invoke(
        &self,
        args: &serde_json::Value,
        campaign: &Campaign,
    ) -> CommandResult<serde_json::Value> {
        let args = parse_args_or_fail::<T>(args)?;
        T::invoke(self, args, campaign).map(|o| {
            o.serialize_data().map_err(|err| Error::InvalidOutputJSON {
                name: self.name().to_string(),
                reason: err.to_string(),
            })
        })?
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
#[derive(TS)]
pub struct CommandEntry {
    pub icon: String,
    pub description: String,
    pub parameters: serde_json::Value,
    #[ts(skip)]
    handler: Box<dyn CommandDyn>,
}

impl CommandEntry {
    /// Invoke the inner command function, deserializes args
    pub fn invoke(
        &self,
        args: &serde_json::Value,
        campaign: &Campaign,
    ) -> CommandResult<serde_json::Value> {
        self.handler.invoke(args, campaign)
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
        lib.register_group(all);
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
        args: &serde_json::Value,
        campaign: &Campaign,
    ) -> CommandResult<serde_json::Value> {
        self.get(name)
            .ok_or_else(|| Error::Unknown(name.to_string()))?
            .invoke(args, campaign)
    }
}

pub trait Register {
    fn register<C: Command>(&mut self, cmd: C);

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
            C::NAME.to_string(),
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

/// Errors that can be caused when running a campaign command.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("Unknown command '{0}'.")]
    Unknown(String),
    #[error("Invalid args for command '{name}' ({reason}).")]
    InvalidArgs { name: String, reason: String },
    #[error("Invalid JSON produced by command '{name}' ({reason}).")]
    InvalidOutputJSON { name: String, reason: String },
}

/// Output for a command containing structured data, the data shape is variable between command types.
/// Can be turned into `Output<serde_json::Value>` by serializing the data.
/// The output may contain a `CampaignMutation`, it's up to the caller to apply it to a `Campaign` to commit the changes.
pub struct Output<T> {
    /// Agent-facing structured data output.
    pub data: T,
    /// User-facing message output.
    pub message: String,
    /// Potential campaign mutation to be applied.
    pub mutation: Option<CampaignMutation>,
}

impl<T: Default> Output<T> {
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            data: T::default(),
            message: message.into(),
            mutation: None,
        }
    }
}

impl<T> Output<T> {
    pub fn new(data: T, message: impl Into<String>) -> Self {
        Self {
            data,
            message: message.into(),
            mutation: None,
        }
    }

    /// New output using the display impl of the typed data.
    pub fn display(data: T) -> Self
    where
        T: std::fmt::Display,
    {
        let message = data.to_string();
        Self {
            data,
            message,
            mutation: None,
        }
    }

    pub fn and_mutate<F>(mut self, f: F) -> Self
    where
        F: FnOnce(&mut Campaign) + Send + 'static,
    {
        self.mutation = Some(CampaignMutation::new(f));
        self
    }

    pub fn serialize_data(self) -> serde_json::Result<Output<serde_json::Value>>
    where
        T: Serialize,
    {
        let data = serde_json::to_value(self.data)?;
        Ok(Output {
            data,
            message: self.message,
            mutation: self.mutation,
        })
    }
}

pub struct CampaignMutation {
    inner: Box<dyn FnOnce(&mut Campaign) + Send + 'static>,
}

impl CampaignMutation {
    pub fn new<F>(f: F) -> Self
    where
        F: FnOnce(&mut Campaign) + Send + 'static,
    {
        Self { inner: Box::new(f) }
    }

    pub fn apply(self, campaign: &mut Campaign) {
        (self.inner)(campaign)
    }
}

pub type CommandResult<T> = std::result::Result<Output<T>, Error>;
