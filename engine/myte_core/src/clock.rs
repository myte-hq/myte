//! In-world date and time of a campaign.
//!
//! The calendar is uniform: a year has 12 months, a month has 30 days, a day has 24 hours.
//! So every [`Duration`] converts to an exact number of seconds, and "one month" always has
//! the same length. The [`Clock`] stores the date parts, not a count of seconds, so a later
//! calendar with named or uneven months keeps the stored dates.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

use crate::Campaign;
use crate::command::{Command, Invoke, Register};
use crate::crud::Patch;
use crate::document::{Document, Print};
use crate::field::LineField;
use crate::icons;
use crate::text::Label;
use crate::validate::Issues;

/// Clock commands.
pub fn commands<T: Register>(reg: &mut T) {
    reg.register(SetClock);
    reg.register(AdvanceClock);
}

pub const MONTHS_PER_YEAR: u8 = 12;
pub const DAYS_PER_MONTH: u8 = 30;
pub const HOURS_PER_DAY: u8 = 24;
pub const MINUTES_PER_HOUR: u8 = 60;
pub const SECONDS_PER_MINUTE: u8 = 60;

/// The current in-world date and time of a campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "core/")]
pub struct Clock {
    /// Name of the era, for flavor only. No rule reads it.
    pub era: Option<LineField>,
    /// Can be zero or negative.
    pub year: i32,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 30.
    pub day: u8,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 59.
    pub second: u8,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            era: None,
            year: 1,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

impl Clock {
    /// The era, if any, as a string.
    pub fn era(&self) -> Option<&str> {
        self.era.as_ref().map(LineField::as_str)
    }

    /// Date and time with no era: `1203-04-12 21:30:00`.
    pub fn compact(&self) -> String {
        format!(
            "{}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// Collect one issue per field out of range, and the issues of the era.
    pub fn validate(&self, issues: &mut Issues) {
        issues.field("era", &self.era);
        let ranges = [
            ("month", self.month, 1, MONTHS_PER_YEAR),
            ("day", self.day, 1, DAYS_PER_MONTH),
            ("hour", self.hour, 0, HOURS_PER_DAY - 1),
            ("minute", self.minute, 0, MINUTES_PER_HOUR - 1),
            ("second", self.second, 0, SECONDS_PER_MINUTE - 1),
        ];
        for (name, value, min, max) in ranges {
            if !(min..=max).contains(&value) {
                issues.add(name, format!("is {value}, must be {min} to {max}"));
            }
        }
    }

    /// Move the clock forward by `duration`. Fails, and changes nothing, if the clock is
    /// not valid or the year leaves the range of `i32`.
    pub fn advance(&mut self, duration: Duration) -> Result<(), ClockError> {
        let mut issues = Issues::new();
        self.validate(&mut issues);
        if !issues.is_empty() {
            return Err(ClockError::Validation(issues));
        }
        let elapsed = i64::try_from(duration.seconds()).map_err(|_| ClockError::Overflow)?;
        let total = self
            .to_seconds()
            .checked_add(elapsed)
            .ok_or(ClockError::Overflow)?;
        let year = i32::try_from(total.div_euclid(Unit::Year.seconds() as i64))
            .map_err(|_| ClockError::Overflow)?;
        let mut rest = total.rem_euclid(Unit::Year.seconds() as i64) as u64;
        let mut take = |unit: Unit| {
            let n = rest / unit.seconds();
            rest %= unit.seconds();
            n as u8
        };
        self.year = year;
        self.month = take(Unit::Month) + 1;
        self.day = take(Unit::Day) + 1;
        self.hour = take(Unit::Hour);
        self.minute = take(Unit::Minute);
        self.second = take(Unit::Second);
        Ok(())
    }

    /// Seconds since the start of year 0.
    fn to_seconds(&self) -> i64 {
        i64::from(self.year) * Unit::Year.seconds() as i64
            + (u64::from(self.month) - 1) as i64 * Unit::Month.seconds() as i64
            + (u64::from(self.day) - 1) as i64 * Unit::Day.seconds() as i64
            + i64::from(self.hour) * Unit::Hour.seconds() as i64
            + i64::from(self.minute) * Unit::Minute.seconds() as i64
            + i64::from(self.second)
    }
}

/// `Age of Ash, year 1203, month 4, day 12, 21:30:00`.
impl fmt::Display for Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(era) = self.era() {
            write!(f, "{era}, year")?;
        } else {
            write!(f, "Year")?;
        }
        write!(
            f,
            " {}, month {}, day {}, {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

impl Label for Clock {
    fn label(&self) -> Cow<'_, str> {
        self.to_string().into()
    }
}

impl Print for Clock {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.paragraph(self.to_string());
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ClockError {
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
    #[error("The year would leave the supported range. The campaign was not modified.")]
    Overflow,
}

/// A unit of a [`Duration`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
}

impl Unit {
    /// Largest unit first.
    pub const ALL: [Unit; 6] = [
        Unit::Year,
        Unit::Month,
        Unit::Day,
        Unit::Hour,
        Unit::Minute,
        Unit::Second,
    ];

    /// The symbol in duration text.
    pub const fn symbol(self) -> &'static str {
        match self {
            Unit::Year => "y",
            Unit::Month => "mo",
            Unit::Day => "d",
            Unit::Hour => "h",
            Unit::Minute => "m",
            Unit::Second => "s",
        }
    }

    pub const fn seconds(self) -> u64 {
        const MINUTE: u64 = SECONDS_PER_MINUTE as u64;
        const HOUR: u64 = MINUTE * MINUTES_PER_HOUR as u64;
        const DAY: u64 = HOUR * HOURS_PER_DAY as u64;
        const MONTH: u64 = DAY * DAYS_PER_MONTH as u64;
        match self {
            Unit::Year => MONTH * MONTHS_PER_YEAR as u64,
            Unit::Month => MONTH,
            Unit::Day => DAY,
            Unit::Hour => HOUR,
            Unit::Minute => MINUTE,
            Unit::Second => 1,
        }
    }

    fn from_symbol(symbol: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|unit| unit.symbol() == symbol)
    }
}

/// A forward span of in-world time. Text form: numbers with units, largest first by
/// convention, for example `1y 2mo 3d 4h 5m 6s`. See [`Unit::symbol`].
///
/// Not part of any campaign format: the value is only command input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Duration {
    seconds: u64,
}

impl Duration {
    pub const fn from_seconds(seconds: u64) -> Self {
        Self { seconds }
    }

    pub const fn seconds(self) -> u64 {
        self.seconds
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DurationError {
    #[error("the duration is empty; write for example `1d 6h 30m`")]
    Empty,
    #[error("durations only go forward; use set_clock to move the clock back")]
    Negative,
    #[error("expected a number at `{0}`")]
    MissingNumber(String),
    #[error("the number {0} has no unit; use y, mo, d, h, m or s")]
    MissingUnit(u64),
    #[error("unknown unit `{0}`; use y, mo, d, h, m or s")]
    UnknownUnit(String),
    #[error("the unit `{0}` appears more than once")]
    RepeatedUnit(&'static str),
    #[error("the duration is too long")]
    Overflow,
}

impl FromStr for Duration {
    type Err = DurationError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut rest = text.trim_start();
        if rest.is_empty() {
            return Err(DurationError::Empty);
        }
        let mut seen = Vec::new();
        let mut seconds: u64 = 0;
        while !rest.is_empty() {
            if rest.starts_with('-') {
                return Err(DurationError::Negative);
            }
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            if digits == 0 {
                let token = rest.split_whitespace().next().unwrap_or(rest);
                return Err(DurationError::MissingNumber(token.to_string()));
            }
            let number: u64 = rest[..digits]
                .parse()
                .map_err(|_| DurationError::Overflow)?;
            rest = &rest[digits..];

            let letters = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            if letters == 0 {
                return Err(DurationError::MissingUnit(number));
            }
            let symbol = &rest[..letters];
            let unit = Unit::from_symbol(symbol)
                .ok_or_else(|| DurationError::UnknownUnit(symbol.to_string()))?;
            if seen.contains(&unit) {
                return Err(DurationError::RepeatedUnit(unit.symbol()));
            }
            seen.push(unit);
            seconds = number
                .checked_mul(unit.seconds())
                .and_then(|part| seconds.checked_add(part))
                .ok_or(DurationError::Overflow)?;
            rest = rest[letters..].trim_start();
        }
        Ok(Duration { seconds })
    }
}

/// The shortest text with the largest units: 90 minutes print as `1h 30m`.
impl fmt::Display for Duration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.seconds == 0 {
            return write!(f, "0s");
        }
        let mut rest = self.seconds;
        let mut parts = Vec::new();
        for unit in Unit::ALL {
            let n = rest / unit.seconds();
            rest %= unit.seconds();
            if n > 0 {
                parts.push(format!("{n}{}", unit.symbol()));
            }
        }
        write!(f, "{}", parts.join(" "))
    }
}

impl Serialize for Duration {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Duration {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for Duration {
    fn schema_name() -> Cow<'static, str> {
        "Duration".into()
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string"
        })
    }
}

/// Args for the `set_clock` command. See [`SetClock`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SetClockArgs {
    /// Name of the era, for flavor; hard cap at 80 characters. Omit to keep, null to clear.
    #[serde(default, skip_serializing_if = "Patch::is_keep")]
    era: Patch<Option<LineField>>,
    /// Can be zero or negative. Omit to keep.
    year: Option<i32>,
    /// 1 to 12. Omit to keep.
    month: Option<u8>,
    /// 1 to 30. Omit to keep.
    day: Option<u8>,
    /// 0 to 23. Omit to keep.
    hour: Option<u8>,
    /// 0 to 59. Omit to keep.
    minute: Option<u8>,
    /// 0 to 59. Omit to keep.
    second: Option<u8>,
}

/// Command: set fields of the campaign clock.
pub struct SetClock;

impl Command for SetClock {
    const CMD_NAME: &'static str = "set_clock";

    fn description(&self) -> String {
        "Set the in-world date and time, and the era. Fields you omit keep their value. \
         The calendar has 12 months of 30 days and 24-hour days."
            .to_string()
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::edit(), icons::clock()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        let fields = [
            (
                "era",
                args.era.0.as_ref().map(|era| match era {
                    Some(era) => format!("`{}`", era.as_str()),
                    None => "cleared".to_string(),
                }),
            ),
            ("year", args.year.map(|n| n.to_string())),
            ("month", args.month.map(|n| n.to_string())),
            ("day", args.day.map(|n| n.to_string())),
            ("hour", args.hour.map(|n| n.to_string())),
            ("minute", args.minute.map(|n| n.to_string())),
            ("second", args.second.map(|n| n.to_string())),
        ];
        let set = fields
            .into_iter()
            .filter_map(|(name, value)| Some(format!("{name} {}", value?)))
            .collect::<Vec<_>>();
        if set.is_empty() {
            "Set the clock".to_string()
        } else {
            format!("Set the clock: {}", set.join(", "))
        }
    }
}

impl Invoke for SetClock {
    type Args = SetClockArgs;
    type Output<'c> = String;
    type Error = ClockError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut clock = c.clock.clone();
        if let Some(era) = args.era.0 {
            clock.era = era;
        }
        clock.year = args.year.unwrap_or(clock.year);
        clock.month = args.month.unwrap_or(clock.month);
        clock.day = args.day.unwrap_or(clock.day);
        clock.hour = args.hour.unwrap_or(clock.hour);
        clock.minute = args.minute.unwrap_or(clock.minute);
        clock.second = args.second.unwrap_or(clock.second);

        let mut issues = Issues::new();
        clock.validate(&mut issues);
        if !issues.is_empty() {
            return Err(ClockError::Validation(issues));
        }
        if clock == c.clock {
            return Ok("The clock did not change.".to_string());
        }
        let report = format!("Clock set from {} to {clock}.", c.clock);
        c.clock = clock;
        Ok(report)
    }
}

/// Args for the `advance_clock` command. See [`AdvanceClock`].
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AdvanceClockArgs {
    /// Time to add: numbers with units, separated by spaces. Units: `y` years, `mo` months
    /// of 30 days, `d` days, `h` hours, `m` minutes, `s` seconds. Each unit at most once.
    /// For example `2d 6h 30m`.
    by: Duration,
}

/// Command: move the campaign clock forward.
pub struct AdvanceClock;

impl Command for AdvanceClock {
    const CMD_NAME: &'static str = "advance_clock";

    fn description(&self) -> String {
        "Move the in-world clock forward by a duration. To move it back, use set_clock."
            .to_string()
    }

    fn icon(&self) -> Cow<'_, str> {
        format!("{}{}", icons::clock(), icons::forward()).into()
    }

    fn summary(&self, args: &Self::Args, _: &Campaign) -> String {
        format!("Advance the clock by {}", args.by)
    }
}

impl Invoke for AdvanceClock {
    type Args = AdvanceClockArgs;
    type Output<'c> = String;
    type Error = ClockError;

    fn invoke<'c>(
        &self,
        args: Self::Args,
        c: &'c mut Campaign,
    ) -> Result<Self::Output<'c>, Self::Error> {
        let mut clock = c.clock.clone();
        clock.advance(args.by)?;
        let report = format!("Clock advanced by {} to {clock}.", args.by);
        c.clock = clock;
        Ok(report)
    }
}
