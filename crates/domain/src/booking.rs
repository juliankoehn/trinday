//! When others may book time with the user. Knows nothing about who asks.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeDelta, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::event::{Error, Event, Text, When, valid_zone};
use crate::guests::valid_email;
use crate::recur::{busy, span, to_local, to_utc};

type Moments = (DateTime<Utc>, DateTime<Utc>);
/// From and until, in minutes since midnight. A day ends at 1440.
pub type Hours = [u16; 2];

const DAY: u16 = 24 * 60;

/// The hours the user can be booked in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    pub id: Uuid,
    pub name: Text,
    pub tz: String,
    /// Starts with Monday.
    pub weekly: [Vec<Hours>; 7],
    /// Replaces the hours of single days. Without any the day is off.
    #[serde(default)]
    pub days: BTreeMap<NaiveDate, Vec<Hours>>,
}

/// One kind of appointment others can book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offer {
    pub id: Uuid,
    /// Its part of the public address.
    pub slug: String,
    pub title: Text,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub location: Text,
    pub minutes: u16,
    /// Minutes from one possible start to the next.
    pub step: u16,
    /// Minutes that stay free around it.
    pub before: u16,
    pub after: u16,
    /// Minutes that have to be left until it starts.
    pub notice: u32,
    /// How many days ahead it can be booked.
    pub ahead: u16,
    #[serde(default)]
    pub per_day: Option<u16>,
    /// The user has to agree to each booking.
    pub confirm: bool,
    pub active: bool,
    pub schedule_id: Uuid,
    /// Where bookings are written. Empty when that calendar is gone; then nobody can book.
    #[serde(default)]
    pub calendar_id: Option<Uuid>,
}

/// What someone who books says about themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visitor {
    pub name: Text,
    pub email: Text,
    #[serde(default)]
    pub notes: Text,
    pub tz: String,
    /// What they read the page in.
    #[serde(default)]
    pub lang: Lang,
}

/// The tag of a language, such as `de` or `pt-BR`. Whether there are texts for it is decided where they are needed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Lang(String);
impl Lang {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl Default for Lang {
    fn default() -> Self {
        Self("en".into())
    }
}
impl TryFrom<String> for Lang {
    type Error = Error;
    fn try_from(tag: String) -> Result<Self, Error> {
        let fine = tag.len() <= 20 && tag.split('-').all(|part| (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric()));
        if fine { Ok(Self(tag)) } else { Err(Error::TooLong) }
    }
}
impl From<Lang> for String {
    fn from(lang: Lang) -> Self {
        lang.0
    }
}

/// Lower-case letters, digits and single hyphens in between.
pub fn valid_slug(slug: &str) -> bool {
    slug.len() <= 60 && slug.split('-').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

fn length(text: &Text) -> usize {
    text.expose().trim().chars().count()
}

impl Schedule {
    pub fn validate(&self) -> Result<(), Error> {
        let fine = |hours: &Vec<Hours>| hours.iter().all(|[from, until]| from < until && *until <= DAY) && hours.windows(2).all(|two| two[0][1] < two[1][0]);
        if !valid_zone(&self.tz) {
            return Err(Error::UnknownZone);
        }
        if !(1..=100).contains(&length(&self.name)) || self.days.len() > 1000 {
            return Err(Error::TooLong);
        }
        if self.weekly.iter().chain(self.days.values()).all(fine) { Ok(()) } else { Err(Error::InvalidTime) }
    }
}

impl Offer {
    pub fn validate(&self) -> Result<(), Error> {
        if !(1..=200).contains(&length(&self.title)) || length(&self.description) > 2000 || length(&self.location) > 500 || !valid_slug(&self.slug) {
            return Err(Error::TooLong);
        }
        let fine = (5..=DAY).contains(&self.minutes)
            && (5..=DAY).contains(&self.step)
            && self.before.max(self.after) <= 480
            && self.notice <= 60 * 24 * 60
            && (1..=730).contains(&self.ahead)
            && self.per_day != Some(0);
        if fine { Ok(()) } else { Err(Error::InvalidTime) }
    }
}

impl Visitor {
    /// As it is kept, or why it cannot be.
    pub fn checked(self) -> Result<Self, Error> {
        let name = self.name.expose().trim();
        let email = self.email.expose().trim().to_lowercase();
        if name.is_empty() || name.chars().any(char::is_control) || !valid_email(&email) {
            return Err(Error::InvalidGuest);
        }
        if name.chars().count() > 100 || length(&self.notes) > 2000 || self.notes.expose().contains('\0') {
            return Err(Error::TooLong);
        }
        if !valid_zone(&self.tz) {
            return Err(Error::UnknownZone);
        }
        Ok(Self { name: name.into(), email: email.as_str().into(), notes: self.notes.expose().trim().into(), ..self })
    }
}

/// What a clock in the zone shows, and the zone. An unknown one counts as UTC.
pub fn wall_clock(at: DateTime<Utc>, tz: &str) -> (chrono::NaiveDateTime, &'static str) {
    let zone = tz.parse::<Tz>().unwrap_or(Tz::UTC);
    (to_local(at, zone), zone.name())
}

/// When a timed event really happens.
pub fn moments(when: &When) -> Option<Moments> {
    span(when).ok().flatten()
}

/// The times an event takes from the user. A whole day counts from midnight to midnight in `tz`.
pub fn taken(event: &Event, tz: &str, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<Moments>, Error> {
    let zone: Tz = tz.parse().map_err(|_| Error::UnknownZone)?;
    let day = TimeDelta::days(1);
    let midnight = |date: NaiveDate| to_utc(date.and_time(NaiveTime::MIN), zone);
    let mut found = vec![];
    for when in busy(event, from - day, until + day)? {
        let times = match &when {
            When::AllDay { start, end } => (midnight(*start), midnight(*end)),
            When::Timed { .. } => span(&when)?.ok_or(Error::InvalidTime)?,
        };
        if times.1 > from && times.0 < until {
            found.push(times);
        }
    }
    Ok(found)
}

/// Every moment in the range at which the offer can start, in order. `booked` are the starts of its bookings so far.
pub fn slots(offer: &Offer, schedule: &Schedule, busy: &[Moments], booked: &[DateTime<Utc>], now: DateTime<Utc>, (from, to): Moments) -> Result<Vec<DateTime<Utc>>, Error> {
    let zone: Tz = schedule.tz.parse().map_err(|_| Error::UnknownZone)?;
    let minutes = |n: u16| TimeDelta::minutes(n.into());
    let day_of = |at: DateTime<Utc>| to_local(at, zone).date();
    let earliest = from.max(now + TimeDelta::minutes(offer.notice.into()));
    let last_day = day_of(to).min(day_of(now) + TimeDelta::days(offer.ahead.into()));
    let mut found = vec![];
    if !offer.active {
        return Ok(found);
    }
    for day in day_of(earliest).iter_days().take_while(|day| *day <= last_day) {
        let full = offer.per_day.is_some_and(|most| booked.iter().filter(|at| day_of(**at) == day).count() >= most.into());
        if full {
            continue;
        }
        let hours = schedule.days.get(&day).unwrap_or(&schedule.weekly[day.weekday().num_days_from_monday() as usize]);
        for [open, close] in hours {
            let clock = |n: u16| to_utc(day.and_time(NaiveTime::MIN) + minutes(n), zone);
            let (mut start, close) = (clock(*open), clock(*close));
            while start + minutes(offer.minutes) <= close {
                let (first, last) = (start - minutes(offer.before), start + minutes(offer.minutes) + minutes(offer.after));
                if start >= earliest && start < to && !busy.iter().any(|(begin, end)| *begin < last && *end > first) {
                    found.push(start);
                }
                start += minutes(offer.step);
            }
        }
    }
    Ok(found)
}
