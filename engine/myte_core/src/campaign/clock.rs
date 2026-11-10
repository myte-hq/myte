//! In-world date and time of a campaign.
//!
//! A new campaign has no clock: [`Campaign::clock`] is `None` until `set_clock` seeds it
//! with a date. Play needs a seeded clock.
//!
//! The calendar is uniform: a year has 12 months, a month has 30 days, a day has 24 hours.
//! So every [`TimeSpan`] converts to an exact number of seconds, and "one month" always has
//! the same length. The [`Clock`] stores the date parts, not a count of seconds, so a later
//! calendar with named or uneven months keeps the stored dates.

use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

use crate::Campaign;
use crate::command::{Register, command};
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
    /// Name of the era as an optional worldbuilding flavor text.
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
    pub fn advance(&mut self, duration: TimeSpan) -> Result<(), ClockError> {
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

    /// The seconds from `earlier` to this clock. Negative when `earlier` is later.
    pub fn seconds_since(&self, earlier: &Clock) -> i64 {
        self.to_seconds() - earlier.to_seconds()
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
    #[error("The clock is unset. Seed it with set_clock first. The campaign was not modified.")]
    Unset,
    /// The args failed validation. The campaign was not modified.
    #[error("{0}")]
    Validation(Issues),
    #[error("The year would leave the supported range. The campaign was not modified.")]
    Overflow,
}

/// A unit of a [`TimeSpan`].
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

    /// The symbol in time span text.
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, TS)]
#[ts(export_to = "core/")]
#[ts(type = "string")]
pub struct TimeSpan {
    seconds: u64,
}

impl TimeSpan {
    pub const fn from_seconds(seconds: u64) -> Self {
        Self { seconds }
    }

    pub const fn seconds(self) -> u64 {
        self.seconds
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TimeSpanError {
    #[error("the time span is empty; write for example `1d 6h 30m`")]
    Empty,
    #[error("time spans only go forward; use set_clock to move the clock back")]
    Negative,
    #[error("expected a number at `{0}`")]
    MissingNumber(String),
    #[error("the number {0} has no unit; use y, mo, d, h, m or s")]
    MissingUnit(u64),
    #[error("unknown unit `{0}`; use y, mo, d, h, m or s")]
    UnknownUnit(String),
    #[error("the unit `{0}` appears more than once")]
    RepeatedUnit(&'static str),
    #[error("the time span is too long")]
    Overflow,
}

impl FromStr for TimeSpan {
    type Err = TimeSpanError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut rest = text.trim_start();
        if rest.is_empty() {
            return Err(TimeSpanError::Empty);
        }
        let mut seen = Vec::new();
        let mut seconds: u64 = 0;
        while !rest.is_empty() {
            if rest.starts_with('-') {
                return Err(TimeSpanError::Negative);
            }
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            if digits == 0 {
                let token = rest.split_whitespace().next().unwrap_or(rest);
                return Err(TimeSpanError::MissingNumber(token.to_string()));
            }
            let number: u64 = rest[..digits]
                .parse()
                .map_err(|_| TimeSpanError::Overflow)?;
            rest = &rest[digits..];

            let letters = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            if letters == 0 {
                return Err(TimeSpanError::MissingUnit(number));
            }
            let symbol = &rest[..letters];
            let unit = Unit::from_symbol(symbol)
                .ok_or_else(|| TimeSpanError::UnknownUnit(symbol.to_string()))?;
            if seen.contains(&unit) {
                return Err(TimeSpanError::RepeatedUnit(unit.symbol()));
            }
            seen.push(unit);
            seconds = number
                .checked_mul(unit.seconds())
                .and_then(|part| seconds.checked_add(part))
                .ok_or(TimeSpanError::Overflow)?;
            rest = rest[letters..].trim_start();
        }
        Ok(TimeSpan { seconds })
    }
}

/// The shortest text with the largest units: 90 minutes print as `1h 30m`.
impl fmt::Display for TimeSpan {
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

impl Serialize for TimeSpan {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TimeSpan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for TimeSpan {
    fn schema_name() -> Cow<'static, str> {
        "TimeSpan".into()
    }

    fn json_schema(_gen: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string"
        })
    }
}

command! {
    /// Command: set fields of the campaign clock.
    pub struct SetClock,
    args = {
        /// Name of the era, for flavor; hard cap at 80 characters. Omit to keep, null to clear.
        #[serde(default, skip_serializing_if = "Patch::is_keep")]
        #[ts(optional = nullable)]
        era: Patch<Option<LineField>>,
        /// Can be zero or negative. Omit to keep. Required when the clock is unset.
        year: Option<i32>,
        /// 1 to 12. Omit to keep. Required when the clock is unset.
        month: Option<u8>,
        /// 1 to 30. Omit to keep. Required when the clock is unset.
        day: Option<u8>,
        /// 0 to 23. Omit to keep. Defaults to 0 when the clock is unset.
        hour: Option<u8>,
        /// 0 to 59. Omit to keep. Defaults to 0 when the clock is unset.
        minute: Option<u8>,
        /// 0 to 59. Omit to keep. Defaults to 0 when the clock is unset.
        second: Option<u8>,
    },
    description = "Set the in-world date and time, and the era. Fields you omit keep their value. \
                   A new campaign has no clock: the first call seeds it, and needs year, month and day. \
                   The calendar has 12 months of 30 days and 24-hour days.",
    icon = [icons::edit(), icons::clock()],
    output = String,
    error = ClockError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl SetClock {
    fn summarize(&self, args: &SetClockArgs, _: &Campaign) -> String {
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

    fn apply(&self, args: SetClockArgs, c: &mut Campaign) -> Result<String, ClockError> {
        let mut clock = match &c.clock {
            Some(clock) => clock.clone(),
            None => {
                let mut issues = Issues::new();
                for (name, given) in [
                    ("year", args.year.is_some()),
                    ("month", args.month.is_some()),
                    ("day", args.day.is_some()),
                ] {
                    if !given {
                        issues.add(name, "is required to seed an unset clock");
                    }
                }
                if !issues.is_empty() {
                    return Err(ClockError::Validation(issues));
                }
                Clock::default()
            }
        };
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
        let report = match &c.clock {
            Some(old) if old == &clock => return Ok("The clock did not change.".to_string()),
            Some(old) => format!("Clock set from {old} to {clock}."),
            None => format!("Clock seeded at {clock}."),
        };
        c.clock = Some(clock);
        Ok(report)
    }
}

command! {
    /// Command: move the campaign clock forward.
    pub struct AdvanceClock,
    args = {
        /// Time to add: numbers with units, separated by spaces. Units: `y` years, `mo` months
        /// of 30 days, `d` days, `h` hours, `m` minutes, `s` seconds. Each unit at most once.
        /// For example `2d 6h 30m`.
        pub by: TimeSpan,
    },
    description = "Move the in-world clock forward by a time span. To move it back, use set_clock.",
    icon = [icons::clock(), icons::forward()],
    output = String,
    error = ClockError,
    summary = Self::summarize,
    invoke = Self::apply,
}

impl AdvanceClock {
    fn summarize(&self, args: &AdvanceClockArgs, _: &Campaign) -> String {
        format!("Advance the clock by {}", args.by)
    }

    fn apply(&self, args: AdvanceClockArgs, c: &mut Campaign) -> Result<String, ClockError> {
        let mut clock = c.clock.clone().ok_or(ClockError::Unset)?;
        clock.advance(args.by)?;
        let report = format!("Clock advanced by {} to {clock}.", args.by);
        c.clock = Some(clock);
        Ok(report)
    }
}
