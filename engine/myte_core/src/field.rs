use derive_more::Display;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Standard text field for longer prose.
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Text {
    pub value: String,
}

/// One-line label field for names, short summaries etc.
#[derive(Clone, Debug, Default, Display, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Label {
    pub value: String,
}

/// A field schema for naming entities with a canonical name and optional alternatives.
/// Prints the canonical name on display. Allows for substring or fuzzy matching. (todo)
/// ..
/// Because the DM is a trained code explorer its very good at looking up things, if u allow it to
/// invent synonyms and nicknames especially.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Name {
    /// "Canonical" term used in e.g. labels
    pub base: String,
    /// Synonyms, nicknames, lead-in terms
    pub alts: Vec<String>,
}

impl Name {
    pub fn new(base: String) -> Self {
        Name {
            base,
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
        self.base.fmt(f)
    }
}

// impl Validate for Name {
//     fn validate_with(&self, _: &mut crate::field::Validation) {}
// }

// impl Validate for Text {
//     fn validate_with(&self, validation: &mut Validation) {
//         if self.value.chars().count() > 1024 {
//             validation.push_issue("Max text length is 1024 characters.")
//         }
//     }
// }
//
// impl Validate for Label {
//     fn validate_with(&self, validation: &mut Validation) {
//         if self.value.chars().count() > 128 {
//             validation.push_issue("Max label length is 128 characters.")
//         }
//     }
// }
//
// impl<T: Validate> Validate for Option<T> {
//     fn validate_with(&self, validation: &mut Validation) {
//         if let Some(val) = self {
//             val.validate_with(validation)
//         }
//     }
// }
