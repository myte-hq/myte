use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::{Campaign, Entity, GetAddress};
use crate::command::{ArgsSchema, Command, CommandError, CommandOutput, CommandResult};
use crate::crud::FieldReport;
use crate::icons;
use indexmap::IndexMap;
use serde::Serialize;

/// **Abstracts over the operation of editing an entity in the campaign.**
/// If the entity has an ID, it is assumed to be part of Args.
/// Forces return of [`EditReport`] as convention.
/// Seperates concerns into:
/// - Find (fallible)
/// - Edit (infallible)
/// ---
/// Any impl can be converted to a [`Command`].
pub trait Edit: Entity + Sized + Send + Sync + 'static {
    const EDIT_CMD_NAME: &'static str;

    type EditArgs: ArgsSchema + GetAddress<Address = Self::Address>;

    /// Diff args with the editable entity. Write to `EditReport`.
    fn diff(&self, args: &Self::EditArgs, report: &mut EditReport);

    /// Apply given args to the entity.
    fn apply(&mut self, args: Self::EditArgs);

    fn build_edit_command() -> EditCommand<Self> {
        EditCommand(PhantomData)
    }
}

pub struct EditCommand<T>(PhantomData<T>);

impl<T: Edit> Command for EditCommand<T> {
    type Args = T::EditArgs;
    type OutputData = EditReport;
    const CMD_NAME: &'static str = T::EDIT_CMD_NAME;

    fn description(&self) -> String {
        let article = T::ARTICLE;
        let entity_name = T::entity_name(false, false);
        format!("Edit {article} {entity_name}")
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::edit(), T::icon()).into()
    }

    fn summary(&self, _: &Self::Args) -> String {
        let article = T::ARTICLE;
        let entity_name = T::entity_name(false, false);
        format!("Update {article} {entity_name}")
        // TODO: Display at least the ID of the entity to update via Args (small trait)
    }

    fn invoke(&self, args: Self::Args, campaign: &Campaign) -> CommandResult<Self::OutputData> {
        let addr = args.get_address().clone();
        let entity = T::find(&addr, campaign).ok_or(CommandError::MissingEntity)?;
        let mut report = EditReport::new(T::entity_name(false, false));
        T::diff(entity, &args, &mut report);

        Ok(
            CommandOutput::display(report).and_mutate(move |campaign: &mut Campaign| {
                let entity = T::find_mut(&addr, campaign)
                    .expect("validated; lock held between Command::invoke and Edit::apply");
                T::apply(entity, args)
            }),
        )
    }
}

/// User and agent facing consistent report shape for editing campaign data through commands.
#[derive(Debug, Default, Clone, Serialize)]
pub struct EditReport {
    #[serde(skip)]
    id: Option<String>,
    entity_label: String,
    fields: IndexMap<String, FieldReport>,
}

impl EditReport {
    pub fn new(entity_label: String) -> Self {
        Self {
            id: None,
            entity_label,
            fields: IndexMap::new(),
        }
    }

    pub fn new_with_id(id: String, entity_label: String) -> Self {
        Self {
            id: Some(id),
            entity_label,
            fields: IndexMap::new(),
        }
    }

    pub fn add_field(&mut self, field: impl Into<String>, report: FieldReport) {
        self.fields.insert(field.into(), report);
    }
}

impl Display for EditReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            id,
            entity_label,
            fields,
        } = self;
        if let Some(id) = id {
            writeln!(f, "Edited {entity_label} [ID {id}]")?;
        } else {
            writeln!(f, "Edited {entity_label}")?;
        }
        for (name, report) in fields {
            let text = match report {
                FieldReport::Unchanged => "(=)".to_string(),
                FieldReport::Changed { from, to } => format!("'{from}' -> '{to}'"),
            };
            writeln!(f, "{name}: {text}")?;
        }
        Ok(())
    }
}

macro_rules! patch_edit_methods {
   ($self:ident, $args:ident, [$($f:ident),* $(,)?]) => {
       fn diff(&$self, $args: &Self::EditArgs, report: &mut EditReport) {
           $( report.add_field(stringify!($f), $args.$f.diff(&$self.$f)); )+
       }
       fn apply(&mut $self, $args: Self::EditArgs) {
           $( $args.$f.apply(&mut $self.$f); )+
       }
   };
}

pub(crate) use patch_edit_methods;
