//! Argument validation for crud commands.
//!
//! Field types implement [`Validate`] to check proposed values before
//! they reach a campaign. Create and edit commands collect issues
//! through [`Issues`] and reject the whole command if any field fails.

use std::fmt;

use crate::crud::Patch;

/// Capacity for a type to check its own values.
/// Returns one message per problem found; empty means the value is valid.
/// Messages read as continuations of the field name they are reported under,
/// for example "must not be empty".
pub trait Validate {
    /// Check this value and return one message per problem found.
    fn validate(&self) -> Vec<String>;
}

/// Collects validation issues from named fields.
/// Rendered as the command error text for agents and users.
#[derive(Debug, Default, Clone)]
pub struct Issues {
    entries: Vec<(String, String)>,
}

impl Issues {
    /// New empty issue collection.
    pub fn new() -> Self {
        Self::default()
    }

    /// True when no field reported a problem.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Validate one field and collect its issues under `name`.
    pub fn field(&mut self, name: &str, field: &impl Validate) {
        self.entries.extend(
            field
                .validate()
                .into_iter()
                .map(|issue| (name.to_string(), issue)),
        );
    }
}

impl fmt::Display for Issues {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Validation failed. The campaign was not modified:")?;
        for (name, issue) in &self.entries {
            write!(f, "\n- {name}: {issue}")?;
        }
        Ok(())
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&self) -> Vec<String> {
        match self {
            Some(value) => value.validate(),
            None => Vec::new(),
        }
    }
}

impl<T: Validate> Validate for Patch<T> {
    fn validate(&self) -> Vec<String> {
        match &self.0 {
            Some(value) => value.validate(),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{LineField, NameField};

    #[test]
    fn line_field_passes_under_cap() {
        assert!(LineField::from("x".repeat(80)).validate().is_empty());
        assert!(LineField::from("Short summary.").validate().is_empty());
    }

    #[test]
    fn line_field_rejects_over_cap() {
        let issues = LineField::from("x".repeat(120)).validate();
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("120 characters"));
        assert!(issues[0].contains("80 character cap"));
    }

    #[test]
    fn line_field_cap_counts_display_width() {
        // CJK characters are two columns wide.
        assert!(LineField::from("加".repeat(40)).validate().is_empty());
        assert_eq!(LineField::from("加".repeat(41)).validate().len(), 1);
    }

    #[test]
    fn name_field_rejects_empty() {
        assert!(NameField::new("Falk".into()).validate().is_empty());
        assert_eq!(NameField::new(String::new()).validate().len(), 1);
        let empty_alt = NameField::new("Falk".into()).with_alt(String::new());
        assert_eq!(empty_alt.validate().len(), 1);
    }

    #[test]
    fn optional_and_patch_delegate_to_inner() {
        let long = LineField::from("x".repeat(120));
        assert!(Option::<LineField>::None.validate().is_empty());
        assert_eq!(Some(long.clone()).validate().len(), 1);
        assert!(Patch::<LineField>::default().validate().is_empty());
        assert_eq!(Patch(Some(long)).validate().len(), 1);
    }

    #[test]
    fn issues_display_lists_named_fields() {
        let mut issues = Issues::new();
        issues.field("summary", &LineField::from("x".repeat(120)));
        let text = issues.to_string();
        assert!(text.contains("Validation failed"));
        assert!(text.contains("\n- summary: 120 characters"));
    }
}
