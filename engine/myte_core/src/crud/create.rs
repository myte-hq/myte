//! The create half of CRUD: the [`Create`] trait and its generated [`CreateCommand`].

use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::{Campaign, Entry, Label, Mint};
use crate::command::{ArgsSchema, Command, CommandError, CommandOutput, CommandResult};
use crate::icons;
use serde::Serialize;

/// **Abstracts over the operation of creating an entry in the campaign.**
/// Forces return of [`CreateReport`] as convention.
/// Seperates concerns into:
/// - Create (fallible)
/// - Insert (infallible)
/// ---
/// Any impl can be converted to a [`Command`].
pub trait Create: Entry<Address: Mint> {
    /// Command name for the generated create command, for example `create_house_rule`.
    const CREATE_CMD_NAME: &'static str;

    /// Argument type of the create command.
    type CreateArgs: ArgsSchema + Label;

    /// Attempt to create an instance of entry T.
    fn create(args: Self::CreateArgs) -> Result<Self, CommandError>;

    /// Insert the given entry data into the appropriate campaign structure at the given address.
    fn insert(addr: Self::Address, data: Self, campaign: &mut Campaign);

    /// Build the [`Command`] that inserts new entries of this type into a [`Campaign`].
    fn build_create_command() -> CreateCommand<Self> {
        CreateCommand(PhantomData)
    }
}

/// A generated [`Command`] that creates and inserts an entry of type `T`.
/// Produced by [`Create::build_create_command`].
pub struct CreateCommand<T>(PhantomData<T>);

impl<T: Create<Address: Mint> + Label> Command for CreateCommand<T> {
    type Args = T::CreateArgs;
    type OutputData = CreateReport;

    const CMD_NAME: &'static str = T::CREATE_CMD_NAME;

    fn description(&self) -> String {
        let kind = T::kind().to_string();
        let article = T::ARTICLE;
        format!("Create {article} new {kind}")
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::create(), T::icon()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let kind = T::kind().to_string();
        let label = args.label();
        format!("Create {kind}: {label}")
    }

    fn invoke(&self, args: Self::Args, _: &Campaign) -> CommandResult<Self::OutputData> {
        let address = T::Address::mint();
        let entry = T::create(args)?;
        let report = CreateReport {
            label: entry.label(),
            address: address.to_string(),
            kind: T::kind().to_string(),
        };

        Ok(
            CommandOutput::display(report).and_mutate(|campaign: &mut Campaign| {
                T::insert(address, entry, campaign);
                Ok(())
            }),
        )
    }
}

/// User and agent facing consistent report shape for creating campaign data through commands.
#[derive(Debug, Default, Clone, Serialize)]
pub struct CreateReport {
    /// The kind of entry that was created.
    kind: String,
    /// The address of the new entry.
    address: String,
    /// The label of the new entry.
    label: String,
}

impl Display for CreateReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            kind,
            address,
            label,
        } = self;
        if address.is_empty() {
            writeln!(f, "Created {kind} {label}")?;
        } else {
            writeln!(f, "Created {kind} {label} [#{address}]")?;
        }
        Ok(())
    }
}
