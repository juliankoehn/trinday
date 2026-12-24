use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
use rrule::RRuleSet;
use serde::Serialize;
use uuid::Uuid;

use crate::guests::{Answer, Guest};
use crate::meeting::{Meeting, meeting};
use crate::event::{Details, Error, Event, Lock, Text, When, format_minutes, parse_minutes};

const ICAL: &str = "%Y%m%dT%H%M%S";

/// One date to show. Times are local to the viewer; all-day events carry plain dates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Occurrence {
    pub event_id: Uuid,
    pub calendar_id: Uuid,
    /// Set for a date of a series: its original start in the zone of the event.
    pub original: Option<String>,
    pub title: Text,
    pub location: Text,
    pub notes: Text,
    pub reminders: Vec<i32>,
    pub color: Option<String>,
    pub free: bool,
    pub private: bool,
    pub guests: Vec<Guest>,
    /// What the user answered to an invitation.
    pub answer: Option<Answer>,
    /// Set for a task.
    pub done: Option<bool>,
    pub meeting: Option<Meeting>,
    pub start: String,
    pub end: String,
    pub all_day: bool,
}

/// The moment that names one date of a series.
pub fn original_at(event: &Event, key: &str) -> Result<DateTime<Utc>, Error> {
    let when = &event.details.when;
    Ok(to_utc(when.parse_key(key)?, when.zone()?.unwrap_or(Tz::UTC)))
}

pub(crate) fn to_utc(local: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    if let Some(found) = tz.from_local_datetime(&local).earliest() {
        return found.to_utc();
    }
    // RFC 5545: a time inside the gap uses the offset from before the gap.
    let before = tz.offset_from_utc_datetime(&(local - TimeDelta::hours(24)));
    (local - before.fix()).and_utc()
}

pub(crate) fn to_local(time: DateTime<Utc>, tz: Tz) -> NaiveDateTime {
    time.with_timezone(&tz).naive_local()
}

/// The dates of a rule in wall-clock time. Expanding as if local time were UTC keeps
/// daylight saving changes from dropping or shifting a date inside the library.
pub(crate) struct Series(RRuleSet);

impl Series {
    pub fn new(when: &When, rule: &str) -> Result<Self, Error> {
        if rule.len() > 500 || !rule.chars().all(|c| c.is_ascii_alphanumeric() || ";=,+-".contains(c)) {
            return Err(Error::InvalidRule);
        }
        let known = |part: &str| {
            let (name, value) = part.split_once('=').unwrap_or_default();
            match name {
                "FREQ" => ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].contains(&value),
                "INTERVAL" => value.parse::<u16>().is_ok_and(|n| n > 0),
                "COUNT" => value.parse::<u32>().is_ok_and(|n| n > 0),
                "UNTIL" | "BYDAY" | "BYMONTHDAY" | "BYMONTH" | "BYSETPOS" | "BYYEARDAY" | "BYWEEKNO" | "WKST" => true,
                _ => false,
            }
        };
        if !rule.split(';').all(known) {
            return Err(Error::InvalidRule);
        }
        let mut parts: Vec<String> = Vec::new();
        for part in rule.split(';') {
            parts.push(match part.strip_prefix("UNTIL=") {
                Some(value) => format!("UNTIL={}Z", Until::parse(value, when)?.last().format(ICAL)),
                None => part.to_owned(),
            });
        }
        let set: RRuleSet = format!("DTSTART:{}Z\nRRULE:{}", when.start().format(ICAL), parts.join(";"))
            .parse()
            .map_err(|_| Error::InvalidRule)?;
        Ok(Self(set.limit()))
    }

    pub fn starts(&self) -> impl Iterator<Item = NaiveDateTime> + '_ {
        self.0.into_iter().map(|time| time.naive_utc())
    }

    /// Position of a date and the date before it.
    pub fn find(&self, start: NaiveDateTime) -> Result<(u32, Option<NaiveDateTime>), Error> {
        let mut before = None;
        for (index, time) in (0..).zip(self.starts().take_while(|time| *time <= start)) {
            if time == start {
                return Ok((index, before));
            }
            before = Some(time);
        }
        Err(Error::UnknownOccurrence)
    }
}

/// End of a rule in wall-clock time.
pub(crate) enum Until {
    Day(NaiveDate),
    Time(NaiveDateTime),
}

impl Until {
    pub fn parse(value: &str, when: &When) -> Result<Self, Error> {
        if let Ok(day) = NaiveDate::parse_from_str(value, "%Y%m%d") {
            return Ok(Self::Day(day));
        }
        let time = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), ICAL).map_err(|_| Error::InvalidRule)?;
        Ok(Self::Time(match when.zone()? {
            Some(tz) if value.ends_with('Z') => to_local(time.and_utc(), tz),
            _ => time,
        }))
    }

    pub fn last(&self) -> NaiveDateTime {
        match self {
            Self::Day(day) => day.and_time(NaiveTime::MIN) + TimeDelta::seconds(86_399),
            Self::Time(time) => *time,
        }
    }

    /// A day is what the user chose, so only whole days move it.
    pub fn map(self, days: TimeDelta, shift: impl Fn(NaiveDateTime) -> NaiveDateTime) -> Self {
        match self {
            Self::Day(day) => Self::Day(day + days),
            Self::Time(time) => Self::Time(shift(time)),
        }
    }

    pub fn write(&self, when: &When) -> Result<String, Error> {
        Ok(match (self, when.zone()?) {
            (Self::Time(time), Some(tz)) => format!("{}Z", to_utc(*time, tz).format(ICAL)),
            (Self::Time(time), None) => time.format("%Y%m%d").to_string(),
            (Self::Day(day), _) => day.format("%Y%m%d").to_string(),
        })
    }
}

/// The moments a timed event covers.
pub(crate) fn span(when: &When) -> Result<Option<(DateTime<Utc>, DateTime<Utc>)>, Error> {
    let When::Timed { start, end, .. } = when else { return Ok(None) };
    let tz = when.zone()?.ok_or(Error::UnknownZone)?;
    let first = to_utc(*start, tz);
    // The hour lost in spring can swallow a short event; keep its length then.
    let last = Some(to_utc(*end, tz)).filter(|last| *last > first).unwrap_or(first + when.length());
    Ok(Some((first, last)))
}

/// All dates that touch the days from `from` up to, but not including, `to`.
pub fn expand(event: &Event, from: NaiveDate, to: NaiveDate, view_tz: &str) -> Result<Vec<Occurrence>, Error> {
    let view: Tz = view_tz.parse().map_err(|_| Error::UnknownZone)?;
    let mut found = Vec::new();
    each(event, from, to, |original, details, when| {
        found.extend(show(event, original, details, when, (from, to), view)?);
        Ok(())
    })?;
    found.sort_by(|a, b| a.start.cmp(&b.start));
    Ok(found)
}

/// When the event takes time from the user between two moments, without saying what it is.
pub fn busy(event: &Event, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<When>, Error> {
    Ok(busy_at(event, from, until)?.into_iter().map(|(when, ..)| when).collect())
}

/// The same with the title. Single dates of a series can have another one.
pub fn busy_with_title(event: &Event, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<(When, Text)>, Error> {
    Ok(busy_at(event, from, until)?.into_iter().map(|(when, _, title)| (when, title)).collect())
}

/// When, where and what. Single dates of a series can differ in all of it.
pub(crate) fn busy_at(event: &Event, from: DateTime<Utc>, until: DateTime<Utc>) -> Result<Vec<(When, Text, Text)>, Error> {
    let mut found = Vec::new();
    if matches!(event.locked, Some(Lock::Copy | Lock::Foreign)) {
        return Ok(found);
    }
    each(event, from.date_naive(), until.date_naive() + TimeDelta::days(1), |_, details, when| {
        let (start, end) = span(when)?.unwrap_or_else(|| (when.start().and_utc(), (when.start() + when.length()).and_utc()));
        let away = details.free || matches!(details.answer, Some(Answer::Open | Answer::Declined));
        if !away && start < end && end > from && start < until {
            found.push((when.clone(), details.location.clone(), details.title.clone()));
        }
        Ok(())
    })?;
    Ok(found)
}

/// Visits every date that may touch the given days, and some around them.
fn each(event: &Event, from: NaiveDate, to: NaiveDate, mut add: impl FnMut(Option<String>, &Details, &When) -> Result<(), Error>) -> Result<(), Error> {
    if event.task.as_ref().is_some_and(|task| !task.planned) {
        return Ok(());
    }
    let details = &event.details;
    let Some(rule) = &event.rule else { return add(None, details, &details.when) };
    // Zones are at most 26 hours apart.
    let stop = to.and_time(NaiveTime::MIN) + TimeDelta::hours(27);
    let begin = from.and_time(NaiveTime::MIN) - details.when.length() - TimeDelta::hours(27);
    for start in Series::new(&details.when, rule)?.starts().take_while(|start| *start < stop).filter(|start| *start >= begin) {
        let key = details.when.key(start);
        if !event.exceptions.iter().any(|exception| exception.original == key) {
            add(Some(key), details, &details.when.starting(start))?;
        }
    }
    for exception in &event.exceptions {
        if let Some(changed) = &exception.details {
            add(Some(exception.original.clone()), changed, &changed.when)?;
        }
    }
    Ok(())
}

/// The moment to remind of one date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub at: DateTime<Utc>,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    #[serde(flatten)]
    pub occurrence: Occurrence,
}

/// All reminders from `from` up to, but not including, `to`, in the order they are due.
pub fn reminders(event: &Event, from: DateTime<Utc>, to: DateTime<Utc>, view_tz: &str) -> Result<Vec<Reminder>, Error> {
    let view: Tz = view_tz.parse().map_err(|_| Error::UnknownZone)?;
    if event.task.as_ref().is_some_and(|task| task.done) {
        return Ok(vec![]);
    }
    let all = || event.exceptions.iter().filter_map(|e| e.details.as_ref()).chain([&event.details]).flat_map(|d| &d.reminders);
    let (Some(least), Some(most)) = (all().min(), all().max()) else { return Ok(vec![]) };
    let day = |time: DateTime<Utc>, minutes: i32| (time + TimeDelta::minutes(minutes.into())).date_naive();
    // One day more on each side covers every zone.
    let (first, last) = (day(from, *least) - TimeDelta::days(1), day(to, *most) + TimeDelta::days(2));

    let mut found = Vec::new();
    each(event, first, last, |original, details, when| {
        if details.answer == Some(Answer::Declined) {
            return Ok(());
        }
        let (starts_at, ends_at) = match when {
            When::AllDay { start, end } => (to_utc(start.and_time(NaiveTime::MIN), view), to_utc(end.and_time(NaiveTime::MIN), view)),
            When::Timed { .. } => span(when)?.ok_or(Error::InvalidTime)?,
        };
        let minutes: BTreeSet<i32> = details.reminders.iter().copied().collect();
        let due = minutes.into_iter().map(|minutes| starts_at - TimeDelta::minutes(minutes.into())).filter(|at| (from..to).contains(at));
        let due: Vec<_> = due.collect();
        if due.is_empty() {
            return Ok(());
        }
        if let Some(occurrence) = show(event, original, details, when, (NaiveDate::MIN, NaiveDate::MAX), view)? {
            found.extend(due.into_iter().map(|at| Reminder { at, starts_at, ends_at, occurrence: occurrence.clone() }));
        }
        Ok(())
    })?;
    found.sort_by_key(|reminder| reminder.at);
    Ok(found)
}

/// The same moment on the clock of another zone.
pub fn convert(time: &str, from: &str, to: &str) -> Result<String, Error> {
    let zone = |name: &str| name.parse::<Tz>().map_err(|_| Error::UnknownZone);
    Ok(format_minutes(&to_local(to_utc(parse_minutes(time)?, zone(from)?), zone(to)?)))
}

fn show(
    event: &Event,
    original: Option<String>,
    details: &Details,
    when: &When,
    (from, to): (NaiveDate, NaiveDate),
    view: Tz,
) -> Result<Option<Occurrence>, Error> {
    let (start, end, labels, all_day) = match when {
        When::AllDay { start, end } => {
            (start.and_time(NaiveTime::MIN), end.and_time(NaiveTime::MIN), (start.to_string(), end.to_string()), true)
        }
        When::Timed { .. } => {
            let (first, last) = span(when)?.ok_or(Error::InvalidTime)?;
            let (start, end) = (to_local(first, view), to_local(last, view));
            (start, end, (format_minutes(&start), format_minutes(&end)), false)
        }
    };
    let (from, to) = (from.and_time(NaiveTime::MIN), to.and_time(NaiveTime::MIN));
    if start >= to || (end <= from && start < from) {
        return Ok(None);
    }
    Ok(Some(Occurrence {
        event_id: event.id,
        calendar_id: event.calendar_id,
        original,
        title: details.title.clone(),
        location: details.location.clone(),
        notes: details.notes.clone(),
        reminders: details.reminders.clone(),
        color: details.color.clone(),
        free: details.free,
        private: details.private,
        guests: details.guests.clone(),
        answer: details.answer,
        done: event.task.as_ref().map(|task| task.done),
        meeting: meeting(&details.location, &details.notes),
        start: labels.0,
        end: labels.1,
        all_day,
    }))
}
