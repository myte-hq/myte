use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, ts_rs::TS)]
pub struct Metadata {
    pub pitch: String,
    pub genre: String,
    pub voice: String,
    pub rules: Vec<String>,
}
