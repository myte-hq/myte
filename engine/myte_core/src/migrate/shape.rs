//! Shape steps: campaign JSON of one format to the JSON of the next format.
//!
//! The step for format N edits the JSON so that it fits format N + 1. The loader then sets
//! the `version` field to N + 1. A step reads the JSON of its own format only, never the current
//! Rust types. Data that format N + 1 adds stays empty or default, unless it comes from data
//! that format N + 1 removes. A [semantic step](super::semantic) fills the rest.

use serde_json::Value;

/// Convert the JSON of format `from` to the JSON of format `from + 1`.
pub(super) fn step(from: u8, json: &mut Value) -> Result<(), String> {
    // TODO: an arm for each stable format below `VERSION`, written at the format change after a freeze.
    #[allow(clippy::match_single_binding)]
    match (from, json) {
        (from, _) => todo!("shape step for campaign format {from}"),
    }
}
