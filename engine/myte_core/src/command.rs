//! Command pattern over tools that modify or query campaigns.

use std::borrow::Cow;
use std::result::Result;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Campaign;
use crate::document::Print;

mod macros;
mod registry;

pub(crate) use macros::{command, command_common, command_error, command_struct, query};
pub use registry::{CommandEntry, CommandError, CommandOutput, CommandRegistry, Register};

/// Supertrait covering valid command arg schema types.
/// The [`TS`] bound exports the args to TypeScript, for typed command invocation in frontends.
pub trait ArgsSchema:
    for<'de> Deserialize<'de> + Serialize + JsonSchema + TS + Send + Sync + 'static
{
}

impl<T> ArgsSchema for T where
    T: for<'de> Deserialize<'de> + Serialize + JsonSchema + TS + Send + Sync + 'static
{
}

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
    /// - `uniqueItems` - blocked by GitHub Copilot API.
    fn parameters(&self) -> schemars::Schema {
        args_schema::<Self::Args>()
    }

    /// Icon (emoji) to show in UI to represent this command.
    fn icon(&self) -> Cow<'_, str>;

    /// Generate a summary for a command invocation using the given args.
    /// The summary may access the campaign, to e.g. print labels for entries.
    fn summary(&self, args: &Self::Args, campaign: &Campaign) -> String;
}

/// The JSON schema of the tool args `T`, as an agent gets it.
///
/// Subschemas are inline: `$ref` is unsupported by Ollama and potentially more providers.
/// The root `title` and `description` come from the Rust name and doc comment of `T`.
/// They are written for engine developers, not for the agent, so they are removed.
pub fn args_schema<T: JsonSchema>() -> schemars::Schema {
    let settings =
        schemars::generate::SchemaSettings::default().with(|s| s.inline_subschemas = true);
    let mut schema = settings.into_generator().into_root_schema_for::<T>();
    schema.remove("title");
    schema.remove("description");
    schema
}

/// Implemented for commands that may mutate a campaign.
pub trait Invoke {
    /// Argument type; parsed from JSON and described to agents as a JSON schema.
    /// See [`Command::parameters`] for supported schema properties.
    type Args: ArgsSchema;

    /// Structured output data type. Serialized to JSON in type-erased contexts.
    /// Output may borrow campaign data for printing.
    type Output<'c>: Print;

    type Error: std::error::Error + Send + Sync + 'static;

    /// True if a successful invoke may modify the campaign.
    /// This const should not be set manually; it is `true` by default,
    /// and [`Query`] has a blanket impl of `Invoke`, where it's flipped to `false`,
    /// since queries only borrow `&Campaign` and thus may never mutate.
    /// The rest of the codebase trusts this flag to be truthful by convention.
    const MUTATES: bool = true;

    /// Invoke on a campaign.
    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error>;
}

/// Implemented for commands that are provably read-only.
pub trait Query {
    type Args: ArgsSchema;
    type Output<'c>: Print;
    type Error: std::error::Error + Send + Sync + 'static;

    /// Query a campaign.
    fn query<'c>(&self, args: Self::Args, c: &'c Campaign)
    -> Result<Self::Output<'c>, Self::Error>;
}

impl<T: Query> Invoke for T {
    type Args = T::Args;
    type Output<'c> = T::Output<'c>;
    type Error = T::Error;
    const MUTATES: bool = false;
    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        self.query(args, c)
    }
}
