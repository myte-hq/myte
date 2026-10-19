use std::convert::Infallible;

use crate::Campaign;
use crate::campaign::lore::{LoreId, LoreRef};
use crate::campaign::metadata::schema::FieldValue;
use crate::command::query;
use crate::document::{Document, Print};
use crate::icons;

query! {
    /// Command: Inspect a single campaign entry by its exact ID.
    pub struct Inspect,
    args = {
        /// The kind and ID of the lore entry to inspect.
        pub id: LoreId,
    },
    description = "Inspect a single lore entry by ID.",
    icon = [icons::inspect()],
    output = Inspection<'c>,
    summary = Self::summarize,
    query = Self::read,
}

impl Inspect {
    fn summarize(&self, args: &InspectArgs, _: &Campaign) -> String {
        format!("Inspect {0}", args.id)
    }

    fn read<'c>(&self, args: InspectArgs, c: &'c Campaign) -> Result<Inspection<'c>, Infallible> {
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
