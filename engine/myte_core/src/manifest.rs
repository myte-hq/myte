//! Manifests - layered views into campaign data, used as agent context.

use ts_rs::TS;

use crate::brief::Brief;
use crate::campaign::{Campaign, Label};
use crate::document::{Document, Print};
use crate::table::Table;

impl Print for Brief {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.pairs(vec![
            ("Premise".into(), self.premise.label()),
            ("Genre".into(), self.genre.label()),
            ("Voice".into(), self.voice.label()),
        ]);
    }
}

impl<T: TS + Print> Print for Table<T> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        for (id, entry) in self.iter() {
            doc.section(id.as_str(), |doc| {
                doc.print(entry);
            });
        }
    }
}

/// Campaign manifest: essential info; title, brief, house rules.
pub fn campaign<'a>(c: &'a Campaign) -> Document<'a> {
    let mut doc = Document::new();
    doc.section("Brief", |doc| {
        doc.print(&c.brief);
    });

    doc.section("House Rules", |doc| {
        doc.pairs(
            c.rules
                .iter()
                .map(|(_, rule)| (rule.name.as_str(), rule.summary.as_str())),
        );
    });

    doc
    // TODO: Lore counts.?
}
