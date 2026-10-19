use std::convert::Infallible;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Campaign;
use crate::campaign::lore::{LoreId, LoreRef};
use crate::campaign::metadata::schema::FieldValue;
use crate::command::{Command, Query};
use crate::document::{Document, Print};
use crate::icons;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InspectArgs {
    /// The kind and ID of the lore entry to inspect.
    pub id: LoreId,
}

/// Command: Inspect a single campaign entry by its exact ID.
pub struct Inspect;
impl Command for Inspect {
    const CMD_NAME: &str = "inspect";

    fn description(&self) -> String {
        "Inspect a single lore entry by ID.".to_string()
    }

    fn icon(&self) -> std::borrow::Cow<'_, str> {
        icons::inspect().into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Inspect {0}", args.id)
    }
}

impl Query for Inspect {
    type Args = InspectArgs;
    type Output<'c> = Inspection<'c>;
    type Error = Infallible;

    fn query<'c>(
        &self,
        args: Self::Args,
        c: &'c Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        Ok(match c.lore.find(&args.id) {
            Some(entry) => {
                let metadata = c
                    .meta
                    .list_fields(&args.id)
                    .collect::<Vec<(&String, &FieldValue)>>();
                Inspection::Found { entry, metadata }
            }
            None => Inspection::NotFound(args.id.clone()),
        })
    }
}

#[derive(Debug, PartialEq)]
pub enum Inspection<'c> {
    NotFound(LoreId),
    Found {
        entry: LoreRef<'c>,
        metadata: Vec<(&'c String, &'c FieldValue)>,
    },
}

impl Print for Inspection<'_> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        match self {
            Inspection::NotFound(lore_id) => doc.paragraph(format!(
                "No lore entry with ID [{lore_id}] was found in the campaign."
            )),
            Inspection::Found { entry, metadata } => {
                entry.print(doc);
                if !metadata.is_empty() {
                    doc.section("Metadata", |doc| {
                        doc.fields(metadata.iter().map(|(k, v)| (k.as_str(), v.to_string())))
                    });
                }
            }
        }
    }
}
