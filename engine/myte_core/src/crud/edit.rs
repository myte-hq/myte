//! The edit half of CRUD: the [`Edit`] trait, its generated [`EditCommand`]
//! and the [`EditReport`] they produce.

use std::borrow::Cow;
use std::marker::PhantomData;

use crate::Campaign;
use crate::command::{ArgsSchema, Command, Invoke};
use crate::crud::FieldReport;
use crate::document::Print;
use crate::entry::{Address, Categorize, Stored};
use crate::icons;
use crate::text::Label;
use crate::validate::Issues;
use indexmap::IndexMap;

/// Abstracts over the operation of editing an entry in the campaign.
/// If the entry has an ID, it is assumed to be part of Args.
pub trait Edit: Stored {
    /// Command name for the generated edit command, for example `edit_house_rule`.
    const EDIT_CMD_NAME: &'static str;

    /// Argument type of the edit command. Carries the target [`Address`].
    type EditArgs: ArgsSchema + Address<Self::Address>;

    /// Apply `args` to the entry, recording each change in `report`.
    fn edit(&mut self, args: Self::EditArgs, report: &mut EditReport);

    /// Collect validation issues for the proposed edit args.
    /// Called before [`Edit::edit`]; any found issue blocks the command.
    fn validate_edit(args: &Self::EditArgs, issues: &mut Issues);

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
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
}

impl<T: Edit + Label + Categorize> Invoke for EditCommand<T> {
    type Args = T::EditArgs;
    type Output<'c> = EditReport;
    type Error = EditError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        campaign: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut issues = Issues::new();
        T::validate_edit(&args, &mut issues);
        if !issues.is_empty() {
            return Err(EditError::Validation(issues));
        }
        let entry = T::find_mut(args.address(), campaign).ok_or(EditError::MissingEntry)?;
        let mut report = EditReport::new();
        T::edit(entry, args, &mut report);
        Ok(report)
    }
}

impl<T: Edit + Label + Categorize> Command for EditCommand<T> {
    const CMD_NAME: &'static str = T::EDIT_CMD_NAME;

    fn description(&self) -> String {
        let article = T::CATEGORY.article();
        let category = T::CATEGORY.name().to_string();
        format!(
            "Edit {article} {category}. Omit a field to keep it. \
             Set an optional field to null to clear it."
        )
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::edit(), T::CATEGORY.icon()).into()
    }

    fn summary(&self, args: &Self::Args, campaign: &Campaign) -> String {
        let article = T::CATEGORY.article();
        let category = T::CATEGORY.name().to_string();
        let addr = args.address();

        if addr.to_string().is_empty() {
            format!("Update {article} {category}")
        } else {
            format!(
                "Update {article} {category}: {} [#{addr}]",
                T::find(addr, campaign).short_label()
            )
        }
    }
}

/// User and agent facing consistent report shape for editing campaign data through commands.
#[derive(Debug, Default, Clone)]
pub struct EditReport {
    fields: IndexMap<String, FieldReport>,
}

impl EditReport {
    /// New empty report for an edit of a `kind` entry at `address` with `label`.
    pub fn new() -> Self {
        Self {
            fields: IndexMap::new(),
        }
    }

    /// Record the [`FieldReport`] of one field in this edit.
    pub fn add_field(&mut self, field: impl Into<String>, report: FieldReport) {
        self.fields.insert(field.into(), report);
    }
}

impl Print for EditReport {
    fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
        doc.section("Fields changed", |doc| {
            doc.fields(self.fields.iter().filter_map(|(name, report)| {
                let FieldReport::Changed { from, to } = report else {
                    return None;
                };
                Some((name.as_str(), format!("{from} -> {to}")))
            }));
        });
    }
}
