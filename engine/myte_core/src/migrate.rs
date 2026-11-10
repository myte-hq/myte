//! Migration of stored campaigns to the current format.
//!
//! [`Campaign::load`] reads campaign JSON of the current format or of a stable format. For a
//! stable format below [`VERSION`], it runs two phases, one step per format number:
//!
//! 1. [Shape steps](shape) work on the JSON value. The step for format N gives the JSON of
//!    format N + 1. It adds fields, wraps values and adds empty tables, until the JSON fits
//!    [`Campaign`].
//! 2. [Semantic steps](semantic) work on the loaded [`Campaign`]. They fill new data from old
//!    data with the current engine code, for example edges from a world graph query.
//!
//! A semantic step can only read data that the current format still has. If a later format
//! removes that data, the work moves into the shape step that removes it. That shape step reads
//! the old data through a private struct of the old shape. Only this case needs typed old data.
//!
//! The [fixture](FIXTURES) of each stable format is the contract. It must load through
//! [`Campaign::load`] and give a valid current campaign.
//!
//! No format is stable yet, so no step exists. `migrate/fixtures/v1.json` is the fixture of
//! format 1, ready for its freeze: a sample campaign that uses every type of the format.

mod semantic;
mod shape;
mod tag;

use serde_json::Value;

use crate::campaign::{Campaign, VERSION};

pub use tag::Version;

/// The highest stable campaign format. A format above it is unstable: any commit can change
/// its shape, and saved campaigns of it can then fail to load. When the current format freezes,
/// set this number to [`VERSION`] and add a fixture to `FIXTURES`. Never decrement it.
pub const STABLE_VERSION: u8 = 0;

/// True when the current format is above [`STABLE_VERSION`].
pub const UNSTABLE: bool = VERSION > STABLE_VERSION;

const _: () = assert!(
    VERSION == STABLE_VERSION || VERSION == STABLE_VERSION + 1,
    "the current campaign format must be STABLE_VERSION or the format after it"
);

/// The JSON fixture of each stable format. Index 0 holds format 1.
/// The length follows [`STABLE_VERSION`], so a freeze without a fixture does not compile.
// TODO: at the first freeze, add `include_str!("migrate/fixtures/v1.json")`. The file exists.
// TODO: check that each fixture goes through `Campaign::load` and gives a valid campaign.
#[expect(dead_code, reason = "TODO: no fixture check yet")]
pub(crate) const FIXTURES: [&str; STABLE_VERSION as usize] = [];

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("the campaign has no format version")]
    NoVersion,
    #[error(
        "campaign format {0} is not supported: current is {VERSION}, stable is up to {STABLE_VERSION}"
    )]
    Unsupported(u64),
    #[error("migration from campaign format {from} failed: {reason}")]
    Step { from: u8, reason: String },
    #[error("the campaign does not fit format {VERSION}: {0}")]
    Deserialize(#[from] serde_json::Error),
}

impl Campaign {
    /// Load campaign JSON of the current format or of a stable format.
    pub fn load(mut json: Value) -> Result<Self, LoadError> {
        let found = read_version(&json)?;
        for from in found..VERSION {
            shape::step(from, &mut json).map_err(|reason| LoadError::Step { from, reason })?;
            json["version"] = (from + 1).into();
        }
        let mut campaign: Campaign = serde_json::from_value(json)?;
        for from in found..VERSION {
            semantic::step(from, &mut campaign)
                .map_err(|reason| LoadError::Step { from, reason })?;
        }
        Ok(campaign)
    }
}

/// The format number of campaign JSON, if [`Campaign::load`] can read that format.
fn read_version(json: &Value) -> Result<u8, LoadError> {
    let found = json
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(LoadError::NoVersion)?;
    #[allow(clippy::absurd_extreme_comparisons)]
    match u8::try_from(found) {
        Ok(n) if n == VERSION || (n != 0 && n <= STABLE_VERSION) => Ok(n),
        _ => Err(LoadError::Unsupported(found)),
    }
}
