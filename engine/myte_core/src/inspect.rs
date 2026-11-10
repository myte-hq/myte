use std::borrow::Cow;
use std::convert::Infallible;

use crate::Campaign;
use crate::campaign::lore::{LoreId, LoreRef};
use crate::campaign::metadata::schema::FieldValue;
use crate::command::query;
use crate::document::{Document, Print};
use crate::icons;
use crate::sight::{Access, Sight, Viewer};

query! {
    /// Command: Inspect a single campaign entry by its exact ID.
    /// A character viewer sees only what [`Sight`] shows it.
    pub struct Inspect { pub viewer: Viewer },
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

    pub fn new(viewer: Viewer) -> Self {
        Self { viewer }
    }

    fn read<'c>(&self, args: InspectArgs, c: &'c Campaign) -> Result<Inspection<'c>, Infallible> {
        if self.viewer != Viewer::Omniscient {
            let sight = Sight::new(c, self.viewer.clone());
            let Some(fields) = sight.fields(c, &args.id) else {
                return Ok(Inspection::Unknown(args.id));
            };
            let metadata = match sight.access(&args.id) {
                Access::Full => c.meta.list_fields(&args.id).collect(),
                _ => Vec::new(),
            };
            return Ok(Inspection::Seen {
                id: args.id,
                fields,
                metadata,
            });
        }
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
    /// A character viewer does not know the entry: it is missing or hidden.
    Unknown(LoreId),
    /// The fields that a character viewer sees.
    Seen {
        id: LoreId,
        fields: Vec<(&'static str, Cow<'c, str>)>,
        metadata: Vec<(&'c String, &'c FieldValue)>,
    },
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
            Inspection::Unknown(lore_id) => {
                doc.paragraph(format!("[{lore_id}] is unknown to you."))
            }
            Inspection::Seen {
                id,
                fields,
                metadata,
            } => {
                doc.paragraph(format!("What you know of [{id}]:"));
                doc.fields(fields.iter().map(|(k, v)| (*k, v.as_ref())));
                if !metadata.is_empty() {
                    doc.section("Metadata", |doc| {
                        doc.fields(metadata.iter().map(|(k, v)| (k.as_str(), v.to_string())))
                    });
                }
            }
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
