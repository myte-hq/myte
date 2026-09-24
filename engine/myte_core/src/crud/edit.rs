//! The edit half of CRUD: the [`Edit`] trait, its generated [`EditCommand`]
//! and the [`EditReport`] they produce.

use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::{Address, Campaign, Categorize, Label, Stored};
use crate::command::{ArgsSchema, Command, Invoke};
use crate::crud::FieldReport;
use crate::icons;
use indexmap::IndexMap;
use serde::Serialize;

/// Abstracts over the operation of editing an entry in the campaign.
/// If the entry has an ID, it is assumed to be part of Args.
/// Any impl can be converted to a [`Command`].
pub trait Edit: Stored {
    /// Command name for the generated edit command, for example `edit_house_rule`.
    const EDIT_CMD_NAME: &'static str;

    /// Argument type of the edit command. Carries the target [`Entry::Address`].
    type EditArgs: ArgsSchema + Address<Self::Address>;

    /// Diff args with the editable entry. Write to `EditReport`.
    fn diff(&self, args: &Self::EditArgs, report: &mut EditReport);

    /// Apply given args to the entry.
    fn apply(&mut self, args: Self::EditArgs);

    /// Build the [`Command`] that edits entries of this type in a [`Campaign`].
    fn build_edit_command() -> EditCommand<Self> {
        EditCommand(PhantomData)
    }
}

/// A generated [`Command`] that finds and edits an entry of type `T`.
/// Produced by [`Edit::build_edit_command`].
pub struct EditCommand<T>(PhantomData<T>);

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("missing entry")]
    MissingEntry,
}

impl<T: Edit + Label + Categorize> Invoke for EditCommand<T> {
    type Args = T::EditArgs;
    type Output = EditReport;
    type Error = EditError;

    fn invoke(
        &self,
        args: Self::Args,
        campaign: &mut Campaign,
    ) -> Result<Self::Output, Self::Error> {
        let category = T::category().name().to_string();
        let addr = args.address().clone();
        let entry = T::find_mut(&addr, campaign).ok_or(EditError::MissingEntry)?;
        let mut report = EditReport::new(category, addr.to_string(), entry.label());
        T::diff(entry, &args, &mut report);
        T::apply(entry, args);
        Ok(report)
    }
}

impl<T: Edit + Label + Categorize> Command for EditCommand<T> {
    const CMD_NAME: &'static str = T::EDIT_CMD_NAME;

    fn description(&self) -> String {
        let article = T::ARTICLE;
        let category = T::category().name().to_string();
        format!("Edit {article} {category}")
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::edit(), T::icon()).into()
    }

    fn summary(&self, args: &Self::Args, campaign: &Campaign) -> String {
        let article = T::ARTICLE;
        let category = T::category().name().to_string();
        let addr = args.address();

        let label = T::find(addr, campaign)
            .map(Label::label)
            .unwrap_or("<Unknown>".to_string());

        if addr.to_string().is_empty() {
            format!("Update {article} {category}: {label}")
        } else {
            format!("Update {article} {category}: {label} [#{addr}]")
        }
    }
}

/// User and agent facing consistent report shape for editing campaign data through commands.
#[derive(Debug, Default, Clone, Serialize)]
pub struct EditReport {
    category: String,
    address: String,
    label: String,
    fields: IndexMap<String, FieldReport>,
}

impl EditReport {
    /// New empty report for an edit of a `kind` entry at `address` with `label`.
    pub fn new(category: String, address: String, label: String) -> Self {
        Self {
            category,
            address,
            label,
            fields: IndexMap::new(),
        }
    }

    /// Record the [`FieldReport`] of one field in this edit.
    pub fn add_field(&mut self, field: impl Into<String>, report: FieldReport) {
        self.fields.insert(field.into(), report);
    }
}

impl Display for EditReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (name, report) in &self.fields {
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
       fn diff(&$self, $args: &Self::EditArgs, report: &mut crate::crud::EditReport) {
           $( report.add_field(stringify!($f), $args.$f.diff(&$self.$f)); )+
       }
       fn apply(&mut $self, $args: Self::EditArgs) {
           $( $args.$f.apply(&mut $self.$f); )+
       }
   };
}

pub(crate) use patch_edit_methods;
