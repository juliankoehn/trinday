//! Writes a calendar as an iCalendar file (RFC 5545), so other programs can read it.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, NaiveDateTime, Offset, TimeDelta, TimeZone, Utc};
use chrono_tz::{OffsetComponents, OffsetName, Tz};
use serde::Serialize;
use uuid::Uuid;

use crate::event::{Details, Error, Event, When};
use crate::recur::{Series, Until, to_utc};

const TIME: &str = "%Y%m%dT%H%M%S";
const DAY: &str = "%Y%m%d";
/// Series can go on for ever, the changes of a zone cannot.
const YEARS_AHEAD: i32 = 30;

#[derive(Serialize)]
pub struct Ical {
    pub text: String,
    /// Events that could not be read and are missing in `text`.
    pub failed: Vec<Uuid>,
}

/// `now` is when the file is made.
pub fn ical(name: &str, events: &[Event], now: DateTime<Utc>) -> Ical {
    let (mut parts, mut failed, mut zones) = (Lines::default(), vec![], Zones::default());
    for event in events {
        let mut part = Lines::default();
        match write_event(&mut part, event, now) {
            Ok(()) => {
                parts.0.push_str(&part.0);
                zones.collect(event);
            }
            Err(_) => failed.push(event.id),
        }
    }
    let mut out = Lines::default();
    out.add("BEGIN", "VCALENDAR");
    out.add("VERSION", "2.0");
    out.add("PRODID", "-//Calendar//Export//EN");
    out.add("CALSCALE", "GREGORIAN");
    out.text("NAME", name);
    out.text("X-WR-CALNAME", name);
    zones.write(&mut out, now);
    out.0.push_str(&parts.0);
    out.add("END", "VCALENDAR");
    Ical { text: out.0, failed }
}

#[derive(Default)]
struct Lines(String);

impl Lines {
    /// Lines hold at most 75 bytes; longer ones go on after a line break and a space.
    fn add(&mut self, name: &str, value: &str) {
        let mut width = 0;
        for c in name.chars().chain([':']).chain(value.chars()) {
            if width + c.len_utf8() > 75 {
                self.0.push_str("\r\n ");
                width = 1;
            }
            self.0.push(c);
            width += c.len_utf8();
        }
        self.0.push_str("\r\n");
    }

    fn text(&mut self, name: &str, value: &str) {
        let mut plain = String::with_capacity(value.len());
        for c in value.replace("\r\n", "\n").chars() {
            match c {
                '\\' | ';' | ',' => plain.extend(['\\', c]),
                '\n' | '\r' => plain.push_str("\\n"),
                '\t' => plain.push(c),
                c if c.is_control() => {}
                c => plain.push(c),
            }
        }
        self.add(name, &plain);
    }

    /// A moment in the form that `when` uses.
    fn time(&mut self, name: &str, time: NaiveDateTime, when: &When) {
        match when {
            When::AllDay { .. } => self.add(&format!("{name};VALUE=DATE"), &time.format(DAY).to_string()),
            When::Timed { tz, .. } if is_utc(tz) => self.add(name, &format!("{}Z", time.format(TIME))),
            When::Timed { tz, .. } => self.add(&format!("{name};TZID={tz}"), &time.format(TIME).to_string()),
        }
    }
}

fn is_utc(tz: &str) -> bool {
    ["UTC", "Etc/UTC"].contains(&tz)
}

fn stamp(time: DateTime<Utc>) -> String {
    format!("{}Z", time.format(TIME))
}

fn write_event(out: &mut Lines, event: &Event, now: DateTime<Utc>) -> Result<(), Error> {
    crate::validate(event)?;
    let details = &event.details;
    if let Some(task) = &event.task {
        out.add("BEGIN", "VTODO");
        out.add("UID", &format!("{}-task", event.id));
        out.add("DTSTAMP", &stamp(now));
        describe(out, details);
        if let Some(due) = task.due {
            out.add("DUE;VALUE=DATE", &due.format(DAY).to_string());
        }
        out.add("STATUS", if task.done { "COMPLETED" } else { "NEEDS-ACTION" });
        out.add("END", "VTODO");
        if !task.planned {
            return Ok(());
        }
    }
    // The app does not remind of what is done either.
    let quiet = event.task.as_ref().is_some_and(|task| task.done).then(|| Details { reminders: vec![], ..details.clone() });
    let details = quiet.as_ref().unwrap_or(details);
    let Some(rule) = &event.rule else { return date(out, event.id, details, now, |_| {}) };

    // Other programs always count the start as a date, also when the rule leaves it out.
    let first = Series::new(&details.when, rule)?.starts().next().ok_or(Error::InvalidRule)?;
    let master = Details { when: details.when.starting(first), ..details.clone() };
    let rule = rule.split(';').map(|part| match part.strip_prefix("UNTIL=") {
        Some(until) => Ok(format!("UNTIL={}", end(Until::parse(until, &details.when)?.last(), &details.when)?)),
        None => Ok(part.to_owned()),
    });
    let rule = rule.collect::<Result<Vec<_>, Error>>()?.join(";");
    let mut cancelled = vec![];
    for exception in event.exceptions.iter().filter(|exception| exception.details.is_none()) {
        cancelled.push(details.when.parse_key(&exception.original)?);
    }
    date(out, event.id, &master, now, |out| {
        out.add("RRULE", &rule);
        for original in &cancelled {
            out.time("EXDATE", *original, &details.when);
        }
    })?;
    for exception in &event.exceptions {
        let Some(changed) = &exception.details else { continue };
        let original = details.when.parse_key(&exception.original)?;
        date(out, event.id, changed, now, |out| out.time("RECURRENCE-ID", original, &details.when))?;
    }
    Ok(())
}

/// The last moment of a rule: a date for all-day series, else UTC.
fn end(last: NaiveDateTime, when: &When) -> Result<String, Error> {
    Ok(match when.zone()? {
        Some(tz) => stamp(to_utc(last, tz)),
        None => last.format(DAY).to_string(),
    })
}

fn date(out: &mut Lines, id: Uuid, details: &Details, now: DateTime<Utc>, more: impl FnOnce(&mut Lines)) -> Result<(), Error> {
    let when = &details.when;
    let start = when.start();
    out.add("BEGIN", "VEVENT");
    out.add("UID", &id.to_string());
    out.add("DTSTAMP", &stamp(now));
    out.time("DTSTART", start, when);
    // An end at the start is not allowed. Without one the event takes no time.
    if when.length() > TimeDelta::zero() {
        out.time("DTEND", start + when.length(), when);
    }
    more(out);
    describe(out, details);
    out.add("TRANSP", if details.free { "TRANSPARENT" } else { "OPAQUE" });
    for minutes in &details.reminders {
        out.add("BEGIN", "VALARM");
        out.add("ACTION", "DISPLAY");
        out.text("DESCRIPTION", details.title.expose());
        out.add("TRIGGER", &format!("{}PT{}M", if *minutes > 0 { "-" } else { "" }, minutes.abs()));
        out.add("END", "VALARM");
    }
    out.add("END", "VEVENT");
    Ok(())
}

fn describe(out: &mut Lines, details: &Details) {
    out.text("SUMMARY", details.title.expose());
    for (name, text) in [("LOCATION", &details.location), ("DESCRIPTION", &details.notes)] {
        if !text.expose().is_empty() {
            out.text(name, text.expose());
        }
    }
    if details.private {
        out.add("CLASS", "PRIVATE");
    }
}

/// The zones in use and the years they are needed for.
#[derive(Default)]
struct Zones {
    names: BTreeSet<String>,
    years: Option<(i32, i32)>,
    endless: bool,
}

impl Zones {
    fn collect(&mut self, event: &Event) {
        self.endless |= event.rule.is_some();
        let changed = event.exceptions.iter().filter_map(|exception| exception.details.as_ref());
        for details in [&event.details].into_iter().chain(changed) {
            let When::Timed { start, end, tz } = &details.when else { continue };
            let (from, to) = self.years.unwrap_or((start.year(), end.year()));
            self.years = Some((from.min(start.year()), to.max(end.year())));
            if !is_utc(tz) {
                self.names.insert(tz.clone());
            }
        }
    }

    fn write(&self, out: &mut Lines, now: DateTime<Utc>) {
        let Some((from, to)) = self.years else { return };
        let to = if self.endless { to.max(now.year() + YEARS_AHEAD) } else { to };
        for name in &self.names {
            let Ok(tz) = name.parse::<Tz>() else { continue };
            out.add("BEGIN", "VTIMEZONE");
            out.add("TZID", name);
            write_changes(out, tz, from - 1, to + 1);
            out.add("END", "VTIMEZONE");
        }
    }
}

/// Every change of the clock from the start of one year to the start of the other, and what applied before.
fn write_changes(out: &mut Lines, tz: Tz, from: i32, to: i32) {
    let new_year = |year| Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).single().unwrap_or(DateTime::UNIX_EPOCH).naive_utc();
    let offset = |utc: NaiveDateTime| tz.offset_from_utc_datetime(&utc);
    let state = |utc| (offset(utc).fix().local_minus_utc(), !offset(utc).dst_offset().is_zero());
    let mut write = |at: NaiveDateTime, before: i32| {
        let (after, summer) = state(at);
        let kind = if summer { "DAYLIGHT" } else { "STANDARD" };
        out.add("BEGIN", kind);
        out.add("DTSTART", &(at + TimeDelta::seconds(before.into())).format(TIME).to_string());
        out.add("TZOFFSETFROM", &seconds(before));
        out.add("TZOFFSETTO", &seconds(after));
        if let Some(name) = offset(at).abbreviation() {
            out.text("TZNAME", name);
        }
        out.add("END", kind);
    };
    let mut day = new_year(from);
    write(day, state(day).0);
    while day < new_year(to) {
        let next = day + TimeDelta::days(1);
        if state(next) != state(day) {
            let (mut before, mut after) = (day, next);
            while after - before > TimeDelta::seconds(1) {
                let middle = before + TimeDelta::seconds((after - before).num_seconds() / 2);
                if state(middle) == state(day) { before = middle } else { after = middle }
            }
            write(after, state(day).0);
        }
        day = next;
    }
}

fn seconds(offset: i32) -> String {
    let (sign, all) = (if offset < 0 { '-' } else { '+' }, offset.abs());
    let short = format!("{sign}{:02}{:02}", all / 3600, all / 60 % 60);
    if all % 60 == 0 { short } else { format!("{short}{:02}", all % 60) }
}
