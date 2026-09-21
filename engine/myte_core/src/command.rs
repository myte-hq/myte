//! Functions that modify campaigns.
//!
//! # Myte campaign's command pattern
//! The overall goal of the `command` module is to provide flexible a way to define game commands that can be
//! used by both agents and users. Here is a rough definition of what a command does:
//!
//! - Takes in arguments, in the form of a Rust type that can be parsed from JSON and expressed as a schema via `schemars`.
//! - Returns either a [`CommandError`] or [`CommandOutput`] that contains:
//!     - Structured data that can be serialized to JSON, for agent-facing display and for programatic use.
//!     - A plain text message, for user-facing display
//!     - Optionally a **campaign mutation** - commands only have read access to the campaign data. If they
//!       need to modify it they will provide one of these. The caller is responsible for applying the mutation function to the campaign.
//!       This means commands cannot have side effects unless they are successful - the campaign mutations themselves are infallible.
//! - Provides different kinds of text representation for user interfaces - `NAME`, `description`, `icon`, `summary`.

use std::borrow::Cow;
use std::result::Result;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::campaign::Campaign;
use crate::{directive, graph, lore, rule};

mod registry;

pub use registry::{CommandEntry, CommandRegistry, Register};

/// Result of invoking a [`Command`]: either a [`CommandOutput`] or a [`CommandError`].
pub type CommandResult<T> = Result<CommandOutput<T>, CommandError>;

/// Result of applying a [`CommandMutation`].
pub type CampaignMutationResult = Result<(), CommandError>;

/// Register *all* commands.
pub fn all<T: Register>(reg: &mut T) {
    reg.register_group(directive::commands);
    reg.register_group(rule::commands);
    reg.register_group(lore::commands);
    reg.register_group(graph::commands);
}

/// Supertrait covering valid command arg schema types.
pub trait ArgsSchema:
    for<'de> Deserialize<'de> + Serialize + JsonSchema + Send + Sync + 'static
{
}

impl<T> ArgsSchema for T where
    T: for<'de> Deserialize<'de> + Serialize + JsonSchema + Send + Sync + 'static
{
}

/// Supertrait covering valid command output types.
pub trait OutputSchema: Serialize + Send + Sync + 'static {}

impl<T> OutputSchema for T where T: Serialize + Send + Sync + 'static {}

/// Represents a named function that can be applied to a campaign by the DM (as agent tools) or by users (via registry).
pub trait Command: Send + Sync + 'static {
    /// Argument type; parsed from JSON and described to agents as a JSON schema.
    /// See [`Command::parameters`] for supported schema properties.
    type Args: ArgsSchema;
    /// Structured output data type. Serialized to JSON in type-erased contexts.
    type OutputData: OutputSchema;

    /// Unique command name in snake_case. Used for registry lookups and agent tool calls.
    const CMD_NAME: &'static str;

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

    /// Icon (emoji) to show in UI to represent this command.
    fn icon(&self) -> Cow<'_, str>;

    /// Generate a summary for a command invocation using the given args.
    /// The summary may access the campaign, to e.g. print labels for entries.
    fn summary(&self, args: &Self::Args, campaign: &Campaign) -> String;

    /// Invoke this command on a campaign.
    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData>;
}

/// Errors that can be caused when running a campaign command.
#[derive(Debug, Clone, thiserror::Error)]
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
    /// The command produced output data that failed to serialize to JSON.
    #[error("Invalid JSON produced by command '{name}' ({reason}).")]
    InvalidOutputJSON {
        /// Name of the command that produced the output.
        name: String,
        /// Why the output failed to serialize.
        reason: String,
    },
    /// The addressed campaign entry does not exist.
    #[error("Missing campaign entry")]
    MissingEntry, // TODO: more info
}

/// Output for a command containing structured data, the data shape is variable between command types.
/// Can be turned into `Output<serde_json::Value>` by serializing the data.
/// The output may contain a `CampaignMutation`, it's up to the caller to apply it to a `Campaign` to commit the changes.
pub struct CommandOutput<T> {
    /// Agent-facing structured data output.
    pub data: T,
    /// User-facing message output.
    pub message: String,
    /// Potential campaign mutation to be applied.
    pub mutation: Option<CampaignMutation>,
}

impl<T: Default> CommandOutput<T> {
    /// New output carrying only a user-facing message, with a default data payload.
    pub fn message(message: impl Into<String>) -> Self {
        Self {
            data: T::default(),
            message: message.into(),
            mutation: None,
        }
    }
}

impl<T> CommandOutput<T> {
    /// New output with structured data and a user-facing message.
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

    /// Attach a campaign mutation to this output.
    /// The mutation is infallible and runs once; the caller applies it to commit the change.
    pub fn and_mutate<F>(mut self, f: F) -> Self
    where
        F: FnOnce(&mut Campaign) -> CampaignMutationResult + Send + 'static,
    {
        self.mutation = Some(CampaignMutation::new(f));
        self
    }

    /// Serialize the data payload to JSON, producing a `CommandOutput<serde_json::Value>`.
    pub fn serialize_data(self) -> serde_json::Result<CommandOutput<Value>>
    where
        T: Serialize,
    {
        let data = serde_json::to_value(self.data)?;
        Ok(CommandOutput {
            data,
            message: self.message,
            mutation: self.mutation,
        })
    }
}

/// An infallible, one-shot campaign change produced by a successful [`Command`].
/// See [`CommandOutput`].
///
/// Campaign mutations are expected to succeed if applied right after the command that generated
/// them, but if the campaign was modified since, they may fail.
pub struct CampaignMutation {
    inner: Box<dyn FnOnce(&mut Campaign) -> CampaignMutationResult + Send + 'static>,
}

impl CampaignMutation {
    /// Wrap a closure as a [`CampaignMutation`].
    pub fn new<F>(f: F) -> Self
    where
        F: FnOnce(&mut Campaign) -> CampaignMutationResult + Send + 'static,
    {
        Self { inner: Box::new(f) }
    }

    /// Apply the mutation to the given [`Campaign`], consuming it.
    pub fn apply(self, campaign: &mut Campaign) -> Result<(), CommandError> {
        (self.inner)(campaign)
    }
}
