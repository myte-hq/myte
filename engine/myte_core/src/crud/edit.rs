//! The edit half of CRUD: the [`Edit`] trait, its generated [`EditCommand`]
//! and the [`EditReport`] they produce.

use std::borrow::Cow;
use std::fmt::Display;
use std::marker::PhantomData;

use crate::campaign::{Address, Campaign, Categorize, Label, Stored};
use crate::command::{ArgsSchema, Command, Invoke};
use crate::crud::FieldReport;
use crate::document::Print;
use crate::icons;
use indexmap::IndexMap;
use serde::Serialize;

/// Abstracts over the operation of editing an entry in the campaign.
/// If the entry has an ID, it is assumed to be part of Args.
pub trait Edit: Stored {
    /// Command name for the generated edit command, for example `edit_house_rule`.
    const EDIT_CMD_NAME: &'static str;

    /// Argument type of the edit command. Carries the target [`Address`].
    type EditArgs: ArgsSchema + Address<Self::Address>;

    /// Apply `args` to the entry, recording each change in `report`.
    fn edit(&mut self, args: Self::EditArgs, report: &mut EditReport);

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
        let mut report = EditReport::new(category, addr.to_string(), entry.label().to_string());
        T::edit(entry, args, &mut report);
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

        let label = T::find(addr, campaign).label().to_string();

        if addr.to_string().is_empty() {
            format!("Update {article} {category}: {label}")
        } else {
            format!("Update {article} {category}: {label} [#{addr}]")
        }
    }
}

/// User and agent facing consistent report shape for editing campaign data through commands.
#[derive(Debug, Default, Clone)]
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

impl Print for EditReport {
    fn print<'a>(&'a self, doc: &mut crate::document::Document<'a>) {
        doc.pairs(
            self.fields
                .iter()
                .filter_map(|(name, report)| match report {
                    FieldReport::Changed { from, to } => {
                        Some((name.clone(), format!("'{from}' -> '{to}'")))
                    }
                    FieldReport::Unchanged => None,
                }),
        );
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
