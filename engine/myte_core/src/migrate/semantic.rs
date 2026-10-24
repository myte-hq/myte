//! Semantic steps: fill new data in a loaded campaign from its old data.
//!
//! The step for format N runs after all [shape steps](super::shape). It fills data that format
//! N + 1 added, with the current engine code. Most formats need no semantic step.
//!
//! A step reads the current types, so a later format change can break it. The compiler then
//! shows the step to rewrite. If the later format removes data that the step reads, move the
//! work into the shape step that removes the data.

use crate::campaign::Campaign;

/// Fill the data that format `from + 1` added.
pub(super) fn step(from: u8, campaign: &mut Campaign) -> Result<(), String> {
    // TODO: an arm for each format N where format N + 1 adds data that old data can fill.
    #[allow(clippy::match_single_binding)]
    match (from, campaign) {
        _ => Ok(()),
    }
}
