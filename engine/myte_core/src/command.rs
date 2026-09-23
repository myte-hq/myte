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
use std::fmt::Display;
use std::result::Result;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::campaign::Campaign;
use crate::{directive, graph, lore, meta, rule};

mod registry;

pub use registry::{CommandEntry, CommandError, CommandOutput, CommandRegistry, Register};

/// Register *all* commands.
pub fn all<T: Register>(reg: &mut T) {
    reg.register_group(directive::commands);
    reg.register_group(rule::commands);
    reg.register_group(lore::commands);
    reg.register_group(graph::commands);
    reg.register_group(meta::commands);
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
/// Output must support `Display` for creating an user-facing message, as well as `Serialize` for
/// agent-facing display via messages.
pub trait OutputSchema: Display + Serialize + Send + Sync + 'static {}

impl<T> OutputSchema for T where T: Display + Serialize + Send + Sync + 'static {}

/// Represents a named function that can be applied to a campaign by the DM (as agent tools) or by users (via registry).
pub trait Command: Invoke + Send + Sync + 'static {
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
}

/// Implemented for commands that may mutate a campaign.
pub trait Invoke {
    /// Argument type; parsed from JSON and described to agents as a JSON schema.
    /// See [`Command::parameters`] for supported schema properties.
    type Args: ArgsSchema;

    /// Structured output data type. Serialized to JSON in type-erased contexts.
    type Output: OutputSchema;

    type Error: std::error::Error + Send + Sync + 'static;

    /// True if a successful invoke may modify the campaign.
    const MUTATES: bool = true;

    /// Invoke on a campaign.
    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error>;
}

/// Implemented for commands that are provably read-only.
pub trait Query {
    type Args: ArgsSchema;
    type Output: OutputSchema;
    type Error: std::error::Error + Send + Sync + 'static;

    /// Query a campaign.
    fn query(&self, args: Self::Args, c: &Campaign) -> Result<Self::Output, Self::Error>;
}

impl<T: Query> Invoke for T {
    type Args = T::Args;
    type Output = T::Output;
    type Error = T::Error;
    fn invoke(&self, args: Self::Args, c: &mut Campaign) -> Result<Self::Output, Self::Error> {
        self.query(args, c)
    }
}
