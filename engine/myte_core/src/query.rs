use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QueryArgs {}

pub struct Query;
impl Command for Query {}
impl Query for Query {}
