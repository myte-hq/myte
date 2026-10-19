//! Utilities to edit campaign data.
//!
//! Create and edit commands validate their args before mutating anything;
//! see [`Validate`](crate::validate::Validate) and [`Issues`](crate::validate::Issues).

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

mod create;
mod edit;

pub use create::{Create, CreateCommand, CreateError, CreateReport};
pub use edit::{Edit, EditCommand, EditError, EditReport};

use crate::text::Label;

/// Patch for one field of type `T` in edit args. `None` keeps the field, `Some` replaces it.
///
/// An omitted field keeps its value, so the field needs `#[serde(default)]`. A present field
/// reads as `T`. So `null` clears an optional field (`T = Option<_>`) and fails for a
/// required field. Pair with `skip_serializing_if = "Patch::is_keep"`, so that a kept field
/// is omitted and does not serialize as a clear.
///
/// The schema is the schema of `T`.
#[derive(Debug, Clone)]
pub struct Patch<T>(pub Option<T>);

impl<T> Patch<T> {
    /// True if the patch keeps the current value.
    pub fn is_keep(&self) -> bool {
        self.0.is_none()
    }
}

impl<T: Serialize> Serialize for Patch<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(value) => value.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Patch<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        T::deserialize(deserializer).map(|value| Patch(Some(value)))
    }
}

impl<T: JsonSchema> JsonSchema for Patch<T> {
    fn inline_schema() -> bool {
        T::inline_schema()
    }

    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn schema_id() -> Cow<'static, str> {
        T::schema_id()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }
}

/// The TypeScript type is the type of `T`. The field is optional (`field?: T`) because edit args
/// pair `Patch` with `#[serde(default, skip_serializing_if = ..)]`.
impl<T: TS> TS for Patch<T> {
    type WithoutGenerics = Patch<ts_rs::Dummy>;
    type OptionInnerType = Self;

    fn name(cfg: &ts_rs::Config) -> String {
        T::name(cfg)
    }

    fn inline(cfg: &ts_rs::Config) -> String {
        T::inline(cfg)
    }

    fn visit_dependencies(v: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        T::visit_dependencies(v);
    }

    fn visit_generics(v: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        T::visit_generics(v);
        v.visit::<T>();
    }
}

impl<T: Label + PartialEq> Patch<T> {
    /// Apply the patch to a target value. `None` keeps the current value.
    pub fn apply(self, target: &mut T) -> FieldReport {
        match self.0 {
            None => FieldReport::Unchanged,
            Some(value) => {
                if target == &value {
                    FieldReport::Unchanged
                } else {
                    let from = target.short_label().to_string();
                    let to = value.short_label().to_string();

                    *target = value;

                    FieldReport::Changed { from, to }
                }
            }
        }
    }
}

impl<T> Default for Patch<T> {
    fn default() -> Self {
        Patch(None)
    }
}

/// Per-field change report, collected into an [`EditReport`].
#[derive(Debug, Clone)]
pub enum FieldReport {
    /// The field value did not change.
    Unchanged,
    /// The field value changed.
    Changed {
        /// Label of previous value.
        from: String,
        /// Label of current value.
        to: String,
    },
}
