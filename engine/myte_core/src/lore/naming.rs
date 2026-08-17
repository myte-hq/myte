use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::field::Validate;

/// A field schema for naming entities with a canonical name and optional alternatives.
/// Prints the canonical name on display. Allows for substring or fuzzy matching. (todo)
/// ..
/// Because the DM is a trained code explorer its very good at looking up things, if u allow it to
/// invent synonyms and nicknames especially.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Name {
    /// "Canonical" term used in e.g. labels
    pub name: String,
    /// Synonyms, nicknames, lead-in terms
    pub alts: Vec<String>,
}

impl Name {
    pub fn new(name: String) -> Self {
        Name {
            name,
            alts: Vec::new(),
        }
    }

    pub fn with_alt(mut self, alt_name: String) -> Self {
        self.alts.push(alt_name);
        self
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.name.fmt(f)
    }
}

impl Validate for Name {
    fn validate_with(&self, _: &mut crate::field::Validation) {}
}
