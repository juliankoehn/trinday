//! Writes a calendar as an iCalendar file (RFC 5545), so other programs can read it.

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, NaiveDateTime, Offset, TimeDelta, TimeZone, Utc};
use chrono_tz::{OffsetComponents, OffsetName, Tz};
use serde::Serialize;
use uuid::Uuid;

use crate::event::{Lock, Details, Error, Event, When};
use crate::guests::{Answer, Guest, Owner, Person};
use crate::recur::{Series, Until, to_utc};

pub(crate) const TIME: &str = "%Y%m%dT%H%M%S";
pub(crate) const DAY: &str = "%Y%m%d";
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
        match write_event(&mut part, event, &event.id.to_string(), None, now) {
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
    out.add("PRODID", "-//Trinday//Export//EN");
    out.add("CALSCALE", "GREGORIAN");
    out.text("NAME", name);
    out.text("X-WR-CALNAME", name);
    zones.write(&mut out, now);
    out.0.push_str(&parts.0);
    out.add("END", "VCALENDAR");
    Ical { text: out.0, failed }
}

#[derive(Default)]
pub(crate) struct Lines(pub String);

impl Lines {
    /// Lines hold at most 75 bytes; longer ones go on after a line break and a space.
    pub fn add(&mut self, name: &str, value: &str) {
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

    pub fn text(&mut self, name: &str, value: &str) {
        self.add(name, &escape(value));
    }

    /// A moment in the form that `when` uses.
    fn time(&mut self, name: &str, time: NaiveDateTime, when: &When) {
        let (params, value) = moment(time, when);
        self.add(&format!("{name}{params}"), &value);
    }
}

pub(crate) fn escape(value: &str) -> String {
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
    plain
}

/// Parameters and value of a moment in the form that `when` uses.
pub(crate) fn moment(time: NaiveDateTime, when: &When) -> (String, String) {
    match when {
        When::AllDay { .. } => (";VALUE=DATE".into(), time.format(DAY).to_string()),
        When::Timed { tz, .. } if is_utc(tz) => (String::new(), format!("{}Z", time.format(TIME))),
        When::Timed { tz, .. } => (format!(";TZID={tz}"), time.format(TIME).to_string()),
    }
}

pub(crate) fn trigger(minutes: i32) -> String {
    format!("{}PT{}M", if minutes > 0 { "-" } else { "" }, minutes.abs())
}

/// A new resource for a CalDAV server.
pub(crate) fn single(event: &Event, uid: &str, owner: &Owner, now: DateTime<Utc>) -> Result<String, Error> {
    let (mut part, mut zones, mut out) = (Lines::default(), Zones::default(), Lines::default());
    write_event(&mut part, event, uid, Some(owner), now)?;
    zones.collect(event);
    for (name, value) in [("BEGIN", "VCALENDAR"), ("VERSION", "2.0"), ("PRODID", "-//Trinday//Sync//EN"), ("CALSCALE", "GREGORIAN")] {
        out.add(name, value);
    }
    zones.write(&mut out, now);
    out.0.push_str(&part.0);
    out.add("END", "VCALENDAR");
    Ok(out.0)
}

pub(crate) fn is_utc(tz: &str) -> bool {
    ["UTC", "Etc/UTC"].contains(&tz)
}

pub(crate) fn stamp(time: DateTime<Utc>) -> String {
    format!("{}Z", time.format(TIME))
}

/// Without `owner` nobody can be named as the one who invites, so other programs do not write to the guests.
fn write_event(out: &mut Lines, event: &Event, uid: &str, owner: Option<&Owner>, now: DateTime<Utc>) -> Result<(), Error> {
    crate::validate(event)?;
    let details = &event.details;
    if let Some(task) = &event.task {
        out.add("BEGIN", "VTODO");
        out.add("UID", &format!("{uid}-task"));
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
    let people = |out: &mut Lines, details: &Details| -> Result<(), Error> {
        if let Some(owner) = owner.filter(|_| event.locked == Some(Lock::Copy)) {
            out.add(COPY, &format!("{}/{}/{uid}", owner.mark, event.calendar_id));
            // The names are those of CSS, as RFC 7986 wants them.
            if let Some(color) = &event.details.color {
                out.add("COLOR", color);
            }
        }
        for (name, params, value) in invite(details, event.organizer.as_ref(), owner)? {
            out.add(&format!("{name}{params}"), &value);
        }
        Ok(())
    };
    let call = |out: &mut Lines| {
        if let Some(call) = event.call.filter(|_| owner.is_some()) {
            out.add(CALL, call.name());
        }
    };
    let Some(rule) = &event.rule else {
        return date(out, uid, details, now, |out| {
            call(out);
            people(out, details)
        });
    };

    let (when, rule) = series(&details.when, rule)?;
    let master = Details { when, ..details.clone() };
    let mut cancelled = vec![];
    for exception in event.exceptions.iter().filter(|exception| exception.details.is_none()) {
        cancelled.push(details.when.parse_key(&exception.original)?);
    }
    date(out, uid, &master, now, |out| {
        call(out);
        out.add("RRULE", &rule);
        for original in &cancelled {
            out.time("EXDATE", *original, &details.when);
        }
        people(out, &master)
    })?;
    for exception in &event.exceptions {
        let Some(changed) = &exception.details else { continue };
        let original = details.when.parse_key(&exception.original)?;
        date(out, uid, changed, now, |out| {
            out.time("RECURRENCE-ID", original, &details.when);
            people(out, changed)
        })?;
    }
    Ok(())
}

/// The first date and the rule as other programs read them.
pub(crate) fn series(when: &When, rule: &str) -> Result<(When, String), Error> {
    // They always count the start as a date, also when the rule leaves it out.
    let first = Series::new(when, rule)?.starts().next().ok_or(Error::InvalidRule)?;
    let parts = rule.split(';').map(|part| match part.strip_prefix("UNTIL=") {
        Some(until) => Ok(format!("UNTIL={}", end(Until::parse(until, when)?.last(), when)?)),
        None => Ok(part.to_owned()),
    });
    Ok((when.starting(first), parts.collect::<Result<Vec<_>, Error>>()?.join(";")))
}

/// The last moment of a rule: a date for all-day series, else UTC.
fn end(last: NaiveDateTime, when: &When) -> Result<String, Error> {
    Ok(match when.zone()? {
        Some(tz) => stamp(to_utc(last, tz)),
        None => last.format(DAY).to_string(),
    })
}

fn date(out: &mut Lines, uid: &str, details: &Details, now: DateTime<Utc>, more: impl FnOnce(&mut Lines) -> Result<(), Error>) -> Result<(), Error> {
    let when = &details.when;
    let start = when.start();
    out.add("BEGIN", "VEVENT");
    out.add("UID", uid);
    out.add("DTSTAMP", &stamp(now));
    out.time("DTSTART", start, when);
    // An end at the start is not allowed. Without one the event takes no time.
    if when.length() > TimeDelta::zero() {
        out.time("DTEND", start + when.length(), when);
    }
    more(out)?;
    describe(out, details);
    out.add("TRANSP", if details.free { "TRANSPARENT" } else { "OPAQUE" });
    for minutes in &details.reminders {
        out.add("BEGIN", "VALARM");
        out.add("ACTION", "DISPLAY");
        out.text("DESCRIPTION", details.title.expose());
        out.add("TRIGGER", &trigger(*minutes));
        out.add("END", "VALARM");
    }
    out.add("END", "VEVENT");
    Ok(())
}

/// Marks a copy at the provider and says whose it is, so nobody copies it again.
pub const COPY: &str = "X-JK-COPY";
/// Asks the provider for a video call, or says that it is still making one.
pub const CALL: &str = "X-JK-CALL";

/// Name, parameters and value of each line about people.
type Line = (&'static str, String, String);

fn invite(details: &Details, organizer: Option<&Person>, owner: Option<&Owner>) -> Result<Vec<Line>, Error> {
    let mut lines = match organizer {
        Some(person) if !person.email.expose().is_empty() => vec![("ORGANIZER", cn(person.name.expose()), mailto(person.email.expose()))],
        _ => vec![],
    };
    let own = |guest: &&Guest| owner.is_some_and(|owner| owner.addresses.iter().any(|own| own == guest.email.expose()));
    let guests: Vec<_> = details.guests.iter().filter(|guest| !own(guest)).collect();
    if guests.is_empty() {
        return Ok(lines);
    }
    if let (None, Some(owner)) = (organizer, owner) {
        lines.extend(host(owner)?);
    }
    lines.extend(guests.into_iter().map(attendee));
    Ok(lines)
}

/// The user as the one who invites.
pub(crate) fn host(owner: &Owner) -> Result<[Line; 2], Error> {
    let own = owner.addresses.iter().find(|address| address.contains('@')).ok_or(Error::InvalidGuest)?;
    Ok([("ORGANIZER", String::new(), mailto(own)), ("ATTENDEE", ";ROLE=CHAIR;PARTSTAT=ACCEPTED".into(), mailto(own))])
}

pub(crate) fn attendee(guest: &Guest) -> Line {
    let rsvp = if guest.answer == Answer::Open { ";RSVP=TRUE" } else { "" };
    let params = format!("{};ROLE={};PARTSTAT={}{rsvp}", cn(guest.name.expose()), role(guest.optional), partstat(guest.answer));
    ("ATTENDEE", params, mailto(guest.email.expose()))
}
fn cn(name: &str) -> String {
    if name.is_empty() { String::new() } else { format!(";CN=\"{}\"", crate::guests::plain_name(name)) }
}
fn mailto(email: &str) -> String {
    format!("mailto:{email}")
}
pub(crate) fn role(optional: bool) -> &'static str {
    if optional { "OPT-PARTICIPANT" } else { "REQ-PARTICIPANT" }
}
pub(crate) fn partstat(answer: Answer) -> &'static str {
    match answer {
        Answer::Open => "NEEDS-ACTION",
        Answer::Accepted => "ACCEPTED",
        Answer::Tentative => "TENTATIVE",
        Answer::Declined => "DECLINED",
    }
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
pub(crate) struct Zones {
    names: BTreeSet<String>,
    years: Option<(i32, i32)>,
    endless: bool,
}

impl Zones {
    pub fn collect(&mut self, event: &Event) {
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

    pub fn write(&self, out: &mut Lines, now: DateTime<Utc>) {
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
