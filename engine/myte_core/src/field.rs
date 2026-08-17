use std::fmt::Display;

use schemars::JsonSchema;
use serde::de::value;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A field wrapper type expressing cardinality.
/// Owns the update type and apply logic.
pub trait Field {
    type Value;
    type Update;
    fn apply(&mut self, update: Self::Update) -> Result<FieldChange, Validation>;
    fn get(&self) -> &Self::Value;
    fn get_mut(&mut self) -> &mut Self::Value;
    fn into_inner(self) -> Self::Value;
}

/// Describes the result of a field update operation for feedback display.
pub enum FieldChange {
    Kept,
    Cleared,
    Updated,
}

pub struct Validation {
    next_field_name: Option<String>,
    issues: Vec<Issue>,
}

pub struct Issue {
    pub field_name: Option<String>,
    pub message: String,
}

impl Validation {
    pub fn new() -> Self {
        Self {
            next_field_name: None,
            issues: Vec::new(),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn set_field(&mut self, field_name: impl Into<String>) {
        self.next_field_name = Some(field_name.into());
    }

    pub fn push_issue(&mut self, message: impl Into<String>) {
        self.issues.push(Issue {
            field_name: self.next_field_name.clone(),
            message: message.into(),
        })
    }

    pub fn list_issues(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter()
    }
}

pub trait Validate {
    fn validate_with(&self, validation: &mut Validation);
    fn validate(&self) -> Validation {
        let mut validation = Validation::new();
        self.validate_with(&mut validation);
        validation
    }
}

/// Wrapper around a required data field of type `T`.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "T")]
pub struct ReqField<T: TS> {
    value: T,
}

impl<T: TS> ReqField<T> {
    pub fn new(value: T) -> Self {
        ReqField { value }
    }
}

impl<T: TS + Validate> Field for ReqField<T> {
    type Value = T;
    type Update = FieldUpdate<T>;

    fn apply(&mut self, update: FieldUpdate<T>) -> Result<FieldChange, Validation> {
        if let Some(value) = update.value {
            let validation = value.validate();
            if validation.is_valid() {
                self.value = value;
                Ok(FieldChange::Updated)
            } else {
                Err(validation)
            }
        } else {
            Ok(FieldChange::Kept)
        }
    }

    fn get(&self) -> &Self::Value {
        &self.value
    }

    fn get_mut(&mut self) -> &mut Self::Value {
        &mut self.value
    }

    fn into_inner(self) -> Self::Value {
        self.value
    }
}

impl<T: TS + Display> Display for ReqField<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

/// Represents an update to a required data field.
#[derive(Debug, Clone, JsonSchema, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FieldUpdate<T> {
    /// A value means set; no value means keep.
    pub value: Option<T>,
}

impl<T: JsonSchema> Default for FieldUpdate<T> {
    fn default() -> Self {
        Self { value: None }
    }
}

/// Wrapper around an optional data field of type `T`.
/// Use the `Display` impl to print the field value, or a placeholder if `None`.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "T | null")]
pub struct OptField<T: TS> {
    value: Option<T>,
}

impl<T: TS> OptField<T> {
    pub fn new(value: T) -> Self {
        Self { value: Some(value) }
    }

    pub fn new_empty() -> Self {
        Self { value: None }
    }
}

impl<T: TS + Validate> Field for OptField<T> {
    type Value = Option<T>;
    type Update = OptFieldUpdate<T>;

    fn apply(&mut self, update: OptFieldUpdate<T>) -> Result<FieldChange, Validation> {
        match update.op {
            OptFieldOp::Keep => Ok(FieldChange::Kept),
            OptFieldOp::Remove => {
                self.value = None;
                Ok(FieldChange::Cleared)
            }
            OptFieldOp::Set => {
                let validation = update.value.validate();
                if validation.is_valid() {
                    self.value = update.value;
                    Ok(FieldChange::Updated)
                } else {
                    Err(validation)
                }
            }
        }
    }

    fn get(&self) -> &Self::Value {
        &self.value
    }

    fn get_mut(&mut self) -> &mut Self::Value {
        &mut self.value
    }

    fn into_inner(self) -> Self::Value {
        self.value
    }
}

impl<T: TS> Default for OptField<T> {
    fn default() -> Self {
        Self::new_empty()
    }
}

impl<T: TS + Display> Display for OptField<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.value {
            Some(text) => write!(f, "{text}"),
            None => write!(f, "<not set>"),
        }
    }
}

/// Field update operation for optional fields.
/// Handles the cases of keeping, removing or setting a field.
#[derive(Debug, Clone, Default, JsonSchema, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OptFieldOp {
    /// Keep this field's current value.
    #[default]
    Keep,
    /// Remove this field's current value.
    Remove,
    /// Set this field to a given value.
    Set,
}

/// Represents an update to an optional data field.
/// To avoid troubles with JSON schemas for agent tools, the type is deliberatly *not* written as an enum.
#[derive(Debug, Clone, JsonSchema, Serialize, Deserialize)]
pub struct OptFieldUpdate<T> {
    /// Operation to apply; defaults to `keep` if omitted.
    #[serde(default)]
    pub op: OptFieldOp,
    /// The new value. Only used when op is "set".
    pub value: Option<T>,
}

impl<T: JsonSchema> Default for OptFieldUpdate<T> {
    fn default() -> Self {
        Self {
            op: OptFieldOp::Keep,
            value: None,
        }
    }
}

/// A data field for lists of items, with support for append-or-replace updates.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(type = "[T]")]
pub struct ListField<T: TS> {
    list: Vec<T>,
}

impl<T: TS> ListField<T> {
    pub fn new() -> Self {
        Self { list: Vec::new() }
    }
}

impl<T: TS + Validate> Field for ListField<T> {
    type Value = Vec<T>;
    type Update = ListFieldUpdate<T>;

    fn apply(&mut self, update: ListFieldUpdate<T>) -> Result<FieldChange, Validation> {
        fn validate_list<T: Validate>(list: &[T]) -> Validation {
            let mut validation = Validation::new();
            for (idx, item) in list.iter().enumerate() {
                validation.set_field(format!("[{idx}]"));
                item.validate_with(&mut validation);
            }
            validation
        }

        match update.op {
            ListFieldOp::Keep => Ok(FieldChange::Kept),
            ListFieldOp::Append => {
                let validation = validate_list(&update.values);
                if validation.is_valid() {
                    self.list.extend(update.values);
                    Ok(FieldChange::Updated)
                } else {
                    Err(validation)
                }
            }
            ListFieldOp::Replace => {
                let validation = validate_list(&update.values);
                if validation.is_valid() {
                    self.list = update.values;
                    Ok(FieldChange::Updated)
                } else {
                    Err(validation)
                }
            }
        }
    }

    fn get(&self) -> &Self::Value {
        &self.list
    }

    fn get_mut(&mut self) -> &mut Self::Value {
        &mut self.list
    }

    fn into_inner(self) -> Self::Value {
        self.list
    }
}

impl<T: TS> Default for ListField<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Field update operation for listing fields.
#[derive(Debug, Default, Clone, JsonSchema, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListFieldOp {
    /// Do nothing. Safe default.
    #[default]
    Keep,
    /// Append the set of elements to the list.
    Append,
    /// Replace the list with the set of elements.
    Replace,
}

/// Represents an update to an listing data field.
#[derive(Debug, Clone, JsonSchema, Serialize, Deserialize)]
pub struct ListFieldUpdate<T> {
    /// Operation to apply; defaults to `keep` if omitted.
    #[serde(default)]
    pub op: ListFieldOp,
    /// The list of values to use for the operation.
    #[serde(default)]
    pub values: Vec<T>,
}

impl<T> Default for ListFieldUpdate<T> {
    fn default() -> Self {
        // Default to a safe no-op.
        Self {
            op: ListFieldOp::default(),
            values: Vec::new(),
        }
    }
}

/// Standard text field. Can be long.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Text {
    pub value: String,
}

impl Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl Validate for Text {
    fn validate_with(&self, validation: &mut Validation) {
        if self.value.chars().count() > 1024 {
            validation.push_issue("Max text length is 1024 characters.")
        }
    }
}

/// One-line label field. Must be short.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema, TS)]
#[serde(transparent)]
#[ts(type = "string")]
pub struct Label {
    pub value: String,
}

impl Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl Validate for Label {
    fn validate_with(&self, validation: &mut Validation) {
        if self.value.chars().count() > 128 {
            validation.push_issue("Max label length is 128 characters.")
        }
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate_with(&self, validation: &mut Validation) {
        if let Some(val) = self {
            val.validate_with(validation)
        }
    }
}
