use std::fmt;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::meeting::Call;
use crate::guests::{self, Answer, Guest, Person};
use crate::recur::{Series, to_local, to_utc};

/// Never carries event content, so it may be logged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidTime,
    UnknownZone,
    InvalidRule,
    InvalidReminder,
    InvalidMark,
    InvalidGuest,
    UnknownOccurrence,
    /// The rule names its days in a way that cannot follow a date to another day.
    FixedDays,
    TooLong,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidTime => "invalid time",
            Self::UnknownZone => "unknown time zone",
            Self::InvalidRule => "invalid recurrence rule",
            Self::InvalidReminder => "invalid reminder",
            Self::InvalidMark => "invalid colour or task",
            Self::InvalidGuest => "invalid guest or answer",
            Self::UnknownOccurrence => "no such date in the series",
            Self::FixedDays => "the rule names fixed days",
            Self::TooLong => "content is too long",
        })
    }
}

impl std::error::Error for Error {}

/// Personal content. `Debug` never shows it.
#[derive(Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Text(String);

impl Text {
    pub fn expose(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
impl From<&str> for Text {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}
impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// `end` is exclusive.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum When {
    Timed {
        #[serde(with = "minutes")]
        start: NaiveDateTime,
        #[serde(with = "minutes")]
        end: NaiveDateTime,
        tz: String,
    },
    AllDay {
        start: NaiveDate,
        end: NaiveDate,
    },
}

impl When {
    pub fn timed(start: &str, end: &str, tz: &str) -> Result<Self, Error> {
        Ok(Self::Timed { start: parse_minutes(start)?, end: parse_minutes(end)?, tz: tz.to_owned() })
    }

    /// Whether it is over. All-day events count until midnight in UTC.
    pub fn ended(&self, now: chrono::DateTime<chrono::Utc>) -> bool {
        let last = crate::recur::span(self).ok().flatten().map_or_else(|| (self.start() + self.length()).and_utc(), |(_, end)| end);
        last <= now
    }

    pub fn sort_key(&self) -> (NaiveDateTime, TimeDelta) {
        (self.start(), self.length())
    }

    /// Start as wall-clock time. All-day events start at midnight.
    pub(crate) fn start(&self) -> NaiveDateTime {
        match self {
            Self::Timed { start, .. } => *start,
            Self::AllDay { start, .. } => start.and_time(NaiveTime::MIN),
        }
    }

    pub(crate) fn length(&self) -> TimeDelta {
        match self {
            Self::Timed { start, end, .. } => *end - *start,
            Self::AllDay { start, end } => *end - *start,
        }
    }

    pub(crate) fn zone(&self) -> Result<Option<Tz>, Error> {
        match self {
            Self::Timed { tz, .. } => tz.parse().map(Some).map_err(|_| Error::UnknownZone),
            Self::AllDay { .. } => Ok(None),
        }
    }

    pub(crate) fn starting(&self, start: NaiveDateTime) -> Self {
        let end = start + self.length();
        match self {
            Self::Timed { tz, .. } => Self::Timed { start, end, tz: tz.clone() },
            Self::AllDay { .. } => Self::AllDay { start: start.date(), end: end.date() },
        }
    }

    /// Same instants, written in the zone of `other`, so a series keeps its zone when edited elsewhere.
    pub(crate) fn in_zone_of(&self, other: &Self) -> Result<Self, Error> {
        let (Self::Timed { start, end, tz: own }, Self::Timed { tz, .. }) = (self, other) else {
            return Ok(self.clone());
        };
        if own == tz {
            return Ok(self.clone());
        }
        let (Some(from), Some(to)) = (self.zone()?, other.zone()?) else { return Ok(self.clone()) };
        let convert = |time| to_local(to_utc(time, from), to);
        Ok(Self::Timed { start: convert(*start), end: convert(*end), tz: tz.clone() })
    }

    /// Names one date of a series: its original start.
    pub(crate) fn key(&self, start: NaiveDateTime) -> String {
        match self {
            Self::Timed { .. } => format_minutes(&start),
            Self::AllDay { .. } => start.date().to_string(),
        }
    }

    pub(crate) fn parse_key(&self, key: &str) -> Result<NaiveDateTime, Error> {
        match self {
            Self::Timed { .. } => parse_minutes(key),
            Self::AllDay { .. } => key.parse::<NaiveDate>().map(|day| day.and_time(NaiveTime::MIN)).map_err(|_| Error::InvalidTime),
        }
    }

    fn validate(&self) -> Result<(), Error> {
        let years = NaiveDate::from_ymd_opt(1900, 1, 1)..NaiveDate::from_ymd_opt(2200, 1, 1);
        if !years.contains(&Some(self.start().date())) || self.length() > TimeDelta::days(3660) {
            return Err(Error::InvalidTime);
        }
        self.zone()?;
        let valid = match self {
            Self::Timed { start, end, .. } => end >= start,
            Self::AllDay { start, end } => end > start,
        };
        if valid { Ok(()) } else { Err(Error::InvalidTime) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub title: Text,
    #[serde(default)]
    pub location: Text,
    #[serde(default)]
    pub notes: Text,
    /// Minutes before the start, or before midnight for an all-day event. Negative means after it.
    #[serde(default)]
    pub reminders: Vec<i32>,
    /// Without one it looks like its calendar.
    #[serde(default)]
    pub color: Option<String>,
    /// Takes no time from the user's day.
    #[serde(default)]
    pub free: bool,
    /// Others may only see that the time is taken.
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub guests: Vec<Guest>,
    /// What the user answered. Empty if nobody invited them.
    #[serde(default)]
    pub answer: Option<Answer>,
    pub when: When,
}

pub fn valid_zone(name: &str) -> bool {
    name.parse::<chrono_tz::Tz>().is_ok()
}
pub fn valid_color(color: &str) -> bool {
    (1..=20).contains(&color.len()) && color.bytes().all(|b| b.is_ascii_lowercase())
}
pub fn valid_reminders(reminders: &[i32]) -> bool {
    reminders.len() <= 10 && reminders.iter().all(|minutes| (-1440..=40_320).contains(minutes))
}

impl Details {
    pub(crate) fn validate(&self) -> Result<(), Error> {
        // PostgreSQL cannot store NUL.
        let fits = |text: &Text, max| text.0.chars().count() <= max && !text.0.contains('\0');
        if !(fits(&self.title, 1000) && fits(&self.location, 1000) && fits(&self.notes, 20_000)) {
            return Err(Error::TooLong);
        }
        if !valid_reminders(&self.reminders) {
            return Err(Error::InvalidReminder);
        }
        if !self.color.as_deref().is_none_or(valid_color) {
            return Err(Error::InvalidMark);
        }
        guests::validate(&self.guests)?;
        self.when.validate()
    }
}

/// One date of a series that is cancelled (`details` is empty) or differs from the rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exception {
    pub original: String,
    pub details: Option<Details>,
}

/// Makes an event something to do. It never repeats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub done: bool,
    /// Has a place on the calendar. Otherwise `when` means nothing yet.
    pub planned: bool,
    pub due: Option<NaiveDate>,
    /// How long it will take.
    pub minutes: u16,
}

/// Why an event of a connected account cannot be changed freely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Lock {
    /// Someone else planned it. The user can answer.
    Invitation,
    /// Others meet, and the user is not among them.
    Guests,
    /// It holds more than the app can show, so saving could lose something.
    Format,
    /// It only stands for the time of events in other calendars, and the server keeps it right.
    Copy,
    /// Such a copy that the app made for someone else, or for an account that is gone.
    Foreign,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: Uuid,
    pub calendar_id: Uuid,
    #[serde(flatten)]
    pub details: Details,
    pub rule: Option<String>,
    #[serde(default)]
    pub exceptions: Vec<Exception>,
    #[serde(default)]
    pub task: Option<Task>,
    /// Set by the server only.
    #[serde(default)]
    pub locked: Option<Lock>,
    /// Who invited the user. Set by the server only.
    #[serde(default)]
    pub organizer: Option<Person>,
    /// Asked for, and gone once the event has the link. Never together with a place.
    #[serde(default)]
    pub call: Option<Call>,
    /// Counted by the server; 0 for an event it has not seen yet.
    #[serde(default)]
    pub version: i64,
}

pub fn validate(event: &Event) -> Result<(), Error> {
    event.details.validate()?;
    if event.call.is_some() && (event.task.is_some() || !event.details.location.expose().is_empty()) {
        return Err(Error::InvalidMark);
    }
    if let Some(task) = &event.task {
        if event.rule.is_some() {
            return Err(Error::InvalidRule);
        }
        if !(1..=1440).contains(&task.minutes) {
            return Err(Error::InvalidMark);
        }
    }
    if event.exceptions.len() > 1000 {
        return Err(Error::TooLong);
    }
    let Some(rule) = &event.rule else {
        return if event.exceptions.is_empty() { Ok(()) } else { Err(Error::InvalidRule) };
    };
    Series::new(&event.details.when, rule)?.starts().next().ok_or(Error::InvalidRule)?;
    for exception in &event.exceptions {
        event.details.when.parse_key(&exception.original)?;
        exception.details.as_ref().map_or(Ok(()), Details::validate)?;
    }
    Ok(())
}

const MINUTES: &str = "%Y-%m-%dT%H:%M";

pub(crate) fn parse_minutes(text: &str) -> Result<NaiveDateTime, Error> {
    NaiveDateTime::parse_from_str(text, MINUTES).map_err(|_| Error::InvalidTime)
}
pub(crate) fn format_minutes(time: &NaiveDateTime) -> String {
    time.format(MINUTES).to_string()
}

mod minutes {
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(time: &NaiveDateTime, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&super::format_minutes(time))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<NaiveDateTime, D::Error> {
        super::parse_minutes(&String::deserialize(from)?).map_err(D::Error::custom)
    }
}
