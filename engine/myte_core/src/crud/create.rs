use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::{Campaign, Entity};
use crate::command::{ArgsSchema, Command, CommandError, CommandOutput, CommandResult};
use crate::icons;
use crate::id::Id;
use serde::Serialize;

/// **Abstracts over the operation of creating an entity in the campaign.**
/// Forces return of [`EditReport`] as convention.
/// Seperates concerns into:
/// - Create (fallible)
/// - Insert (infallible)
/// ---
/// Any impl can be converted to a [`Command`].
pub trait Create: Entity + Sized + Send + Sync + 'static {
    const CREATE_CMD_NAME: &'static str;
    const MINT_ID: bool = true;

    type CreateArgs: ArgsSchema;

    /// Attempt to create an instance of entity T.
    fn create(args: Self::CreateArgs, campaign: &Campaign) -> Result<Self, CommandError>;

    /// Insert the given entity ID and data into the appropriate campaign structure.
    /// If ID is none, mints a fresh ID.
    fn insert(id: Option<Id<Self>>, data: Self, campaign: &mut Campaign);

    fn build_create_command() -> CreateCommand<Self> {
        CreateCommand(PhantomData)
    }
}

pub struct CreateCommand<T>(PhantomData<T>);

impl<T: Create> Command for CreateCommand<T> {
    type Args = T::CreateArgs;
    type OutputData = CreateReport;

    const CMD_NAME: &'static str = T::CREATE_CMD_NAME;

    fn description(&self) -> String {
        let entity_name = T::entity_name(false, false);
        format!("Create a new {entity_name}")
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::create(), T::icon()).into()
    }

    fn summary(&self, _: &Self::Args) -> String {
        let entity_name = T::entity_name(false, false);
        format!("Create {entity_name}")
    }

    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData> {
        let id = T::MINT_ID.then_some(Id::mint());
        let data = T::create(args, campaign)?;

        let report = CreateReport {
            id: id.as_ref().map(ToString::to_string),
            entity_label: T::entity_name(false, false),
        };

        Ok(
            CommandOutput::display(report).and_mutate(|campaign: &mut Campaign| {
                T::insert(id, data, campaign);
            }),
        )
    }
}

/// User and agent facing consistent report shape for creating campaign data through commands.
#[derive(Debug, Default, Clone, Serialize)]
pub struct CreateReport {
    id: Option<String>,
    entity_label: String,
}

impl Display for CreateReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { entity_label, id } = self;
        if let Some(id) = id {
            writeln!(f, "Created {entity_label} [ID {id}]")?;
        } else {
            writeln!(f, "Created {entity_label}")?;
        }
        Ok(())
    }
}
