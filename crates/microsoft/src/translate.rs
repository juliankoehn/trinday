//! Microsoft's events as iCalendar and back. A series and its changed dates are one text.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use domain::{CALL, COPY, Component, Property, parse, windows_name, zone_named};
use serde_json::{Map, Value, json};

pub const TEAMS: &str = "teamsForBusiness";
const TIME: &str = "%Y%m%dT%H%M%S";
const DAY: &str = "%Y%m%d";
const LOCAL: &str = "%Y-%m-%dT%H:%M:%S";
const ISO_DAY: &str = "%Y-%m-%d";
/// Where a copy keeps its mark, among the named properties that every program may add.
pub const MARK: &str = "String {00020329-0000-0000-C000-000000000046} Name trindayCopy";
/// All reminders of an event with more than Microsoft takes.
pub const REMINDERS: &str = "String {00020329-0000-0000-C000-000000000046} Name trindayReminders";
/// Names in the app, in rules and at Microsoft.
const WEEKDAYS: [(&str, &str); 7] = [("MO", "monday"), ("TU", "tuesday"), ("WE", "wednesday"), ("TH", "thursday"), ("FR", "friday"), ("SA", "saturday"), ("SU", "sunday")];
const INDEXES: [(&str, &str); 5] = [("1", "first"), ("2", "second"), ("3", "third"), ("4", "fourth"), ("-1", "last")];

/// Whose calendar an event is in.
#[derive(Clone, Default)]
pub struct Extra {
    /// The main address of the account, in lower case.
    pub me: String,
    /// The calendar belongs to the user, who is then the one that answers invitations in it.
    pub main: bool,
}

/// When a date of a series was planned first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Original {
    Day(NaiveDate),
    Time(DateTime<Utc>),
}

#[derive(Debug, PartialEq)]
pub struct Single {
    pub original: Original,
    /// Empty while the date is like its series, so it has to be looked up.
    pub id: Option<String>,
    pub gone: bool,
    /// Need not be there any more.
    pub loose: bool,
    pub event: Map<String, Value>,
    pub answer: Option<&'static str>,
}

/// What to send so that an event says the same as a new text.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// For the event or the whole series.
    pub event: Map<String, Value>,
    /// What the user answers to an invitation.
    pub answer: Option<&'static str>,
    pub dates: Vec<Single>,
    /// A cancelled date takes place again, which only a new plan for the series can do.
    pub revived: bool,
}

pub fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}
fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn escape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        match c {
            '\\' | ';' | ',' => plain.extend(['\\', c]),
            '\n' | '\r' => plain.push_str("\\n"),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    plain
}
/// For a parameter in quotes.
fn quoted(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() && *c != '"').collect()
}

fn address(person: &Value) -> String {
    string(&person["emailAddress"], "address").trim().to_lowercase()
}
pub fn property<'a>(item: &'a Value, id: &str) -> Option<&'a str> {
    items(item, "singleValueExtendedProperties").find(|one| string(one, "id").eq_ignore_ascii_case(id)).and_then(|one| one["value"].as_str())
}

/// The moment of a start or an end.
fn instant(value: &Value) -> Option<DateTime<Utc>> {
    let time = NaiveDateTime::parse_from_str(value["dateTime"].as_str()?.trim_end_matches('Z'), "%Y-%m-%dT%H:%M:%S%.f").ok()?;
    let zone = zone_named(string(value, "timeZone")).unwrap_or(Tz::UTC);
    Some(utc(time, zone))
}
/// In spring an hour is missing. A time in it means the one after.
fn utc(time: NaiveDateTime, zone: Tz) -> DateTime<Utc> {
    let found = zone.from_local_datetime(&time).earliest().or_else(|| zone.from_local_datetime(&(time + TimeDelta::hours(1))).earliest());
    found.map_or_else(|| time.and_utc(), |time| time.with_timezone(&Utc))
}
/// Whole days are midnight on some clock, so the closest midnight is meant.
fn day(time: DateTime<Utc>) -> NaiveDate {
    (time + TimeDelta::hours(12)).date_naive()
}

/// The clock an event was planned on. `None` when nobody knows it and it matters.
fn zone(item: &Value) -> Option<Tz> {
    let named = [string(&item["recurrence"]["range"], "recurrenceTimeZone"), string(item, "originalStartTimeZone")];
    let known = named.into_iter().find_map(|name| if name == "tzone://Microsoft/Utc" { Some(Tz::UTC) } else { zone_named(name) });
    known.or((!item["recurrence"].is_object() || item["isAllDay"] == true).then_some(Tz::UTC))
}

/// Parameters and value of a moment.
fn moment(original: Original, zone: Tz) -> String {
    match original {
        Original::Day(day) => format!(";VALUE=DATE:{}", day.format(DAY)),
        Original::Time(time) if zone == Tz::UTC || zone == Tz::Etc__UTC => format!(":{}Z", time.format(TIME)),
        Original::Time(time) => format!(";TZID={}:{}", zone.name(), time.with_timezone(&zone).format(TIME)),
    }
}
fn when(item: &Value, key: &str) -> Option<Original> {
    let time = instant(&item[key])?;
    Some(if item["isAllDay"] == true { Original::Day(day(time)) } else { Original::Time(time) })
}

/// The date at the end of an id like `OID.abc=.2027-04-30`.
fn occurrence(id: &str, series: &Value) -> Option<Original> {
    let date = NaiveDate::parse_from_str(id.rsplit('.').next()?, ISO_DAY).ok()?;
    match when(series, "start")? {
        Original::Day(_) => Some(Original::Day(date)),
        Original::Time(start) => {
            let zone = zone(series)?;
            Some(Original::Time(utc(date.and_time(start.with_timezone(&zone).time()), zone)))
        }
    }
}
pub fn original(date: &Value, series: &Value) -> Option<Original> {
    let time = DateTime::parse_from_rfc3339(string(date, "originalStart")).ok().map(|time| time.with_timezone(&Utc));
    match time {
        Some(time) if series["isAllDay"] == true => Some(Original::Day(day(time))),
        Some(time) => Some(Original::Time(time)),
        None => occurrence(string(date, "occurrenceId"), series),
    }
}

fn weekday(day: Weekday) -> &'static str {
    WEEKDAYS[day.num_days_from_monday() as usize].1
}

/// The rule of a series that starts on `start`.
fn rule(recurrence: &Value, start: NaiveDate) -> Option<String> {
    let (pattern, range) = (&recurrence["pattern"], &recurrence["range"]);
    let every = pattern["interval"].as_u64().unwrap_or(1).max(1);
    let days: Vec<_> = items(pattern, "daysOfWeek").filter_map(|day| WEEKDAYS.iter().find(|(_, name)| day.as_str().is_some_and(|day| day.eq_ignore_ascii_case(name)))).collect();
    let names = days.iter().map(|(short, _)| *short).collect::<Vec<_>>().join(",");
    let kind = string(pattern, "type");
    let mut parts = vec![format!("FREQ={}", match kind {
        "daily" => "DAILY",
        "weekly" => "WEEKLY",
        "absoluteMonthly" | "relativeMonthly" => "MONTHLY",
        "absoluteYearly" | "relativeYearly" => "YEARLY",
        _ => return None,
    })];
    if every > 1 {
        parts.push(format!("INTERVAL={every}"));
    }
    if kind.ends_with("Yearly") && !(kind == "absoluteYearly" && pattern["month"] == start.month() && pattern["dayOfMonth"] == start.day() && (start.month(), start.day()) != (2, 29)) {
        parts.push(format!("BYMONTH={}", pattern["month"].as_u64()?));
    }
    match kind {
        "weekly" => {
            // Without it the rule follows the event to another day.
            if !matches!(days[..], [(_, only)] if *only == weekday(start.weekday())) && !days.is_empty() {
                parts.push(format!("BYDAY={names}"));
            }
            let first = string(pattern, "firstDayOfWeek");
            if every > 1 && let Some((short, _)) = WEEKDAYS.iter().find(|(_, name)| first.eq_ignore_ascii_case(name)).filter(|(short, _)| *short != "MO") {
                parts.push(format!("WKST={short}"));
            }
        }
        "relativeMonthly" | "relativeYearly" => {
            let index = INDEXES.iter().find(|(_, name)| string(pattern, "index").eq_ignore_ascii_case(name)).map_or("1", |(n, _)| n);
            match days[..] {
                [] => return None,
                [(only, _)] => parts.push(format!("BYDAY={index}{only}")),
                _ => parts.extend([format!("BYDAY={names}"), format!("BYSETPOS={index}")]),
            }
        }
        "absoluteMonthly" | "absoluteYearly" => {
            let date = pattern["dayOfMonth"].as_u64()?;
            // Microsoft takes the last day of a month that is too short.
            if date > 28 && (kind == "absoluteMonthly" || pattern["month"] == 2) {
                parts.extend([format!("BYMONTHDAY={}", (28..=date).map(|day| day.to_string()).collect::<Vec<_>>().join(",")), "BYSETPOS=-1".into()]);
            } else if date != u64::from(start.day()) {
                parts.push(format!("BYMONTHDAY={date}"));
            }
        }
        _ => {}
    }
    match string(range, "type") {
        "endDate" => parts.push(format!("UNTIL={}", NaiveDate::parse_from_str(string(range, "endDate"), ISO_DAY).ok()?.format(DAY))),
        "numbered" => parts.push(format!("COUNT={}", range["numberOfOccurrences"].as_u64()?)),
        _ => {}
    }
    Some(parts.join(";"))
}

/// The other way round. `None` for a rule that Microsoft has no words for.
fn recurrence(rule: &str, start: NaiveDateTime, zone: Option<Tz>) -> Option<Value> {
    let (mut freq, mut every, mut end, mut first) = ("", 1, json!({ "type": "noEnd" }), "monday");
    let (mut days, mut dates, mut month, mut position) = (vec![], vec![], None, None);
    let name = |short: &str| WEEKDAYS.iter().find(|(known, _)| *known == short).map(|(_, name)| *name);
    for part in rule.split(';').filter(|part| !part.is_empty()) {
        let (key, value) = part.split_once('=')?;
        match key {
            "FREQ" => freq = value,
            "INTERVAL" => every = value.parse::<u32>().ok().filter(|every| (1..=999).contains(every))?,
            "COUNT" => end = json!({ "type": "numbered", "numberOfOccurrences": value.parse::<u32>().ok().filter(|count| (1..=999).contains(count))? }),
            "UNTIL" => {
                let last = match NaiveDate::parse_from_str(value, DAY) {
                    Ok(day) => day,
                    Err(_) => {
                        let time = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), TIME).ok()?;
                        let local = zone.filter(|_| value.ends_with('Z')).map_or(time, |zone| time.and_utc().with_timezone(&zone).naive_local());
                        // A date that would start later that day is out.
                        if local.time() < start.time() { local.date().pred_opt()? } else { local.date() }
                    }
                };
                end = json!({ "type": "endDate", "endDate": last.format(ISO_DAY).to_string() });
            }
            "WKST" => first = name(value)?,
            "BYDAY" => days = value.split(',').map(|day| Some((day.get(..day.len().checked_sub(2)?)?, name(day.get(day.len() - 2..)?)?))).collect::<Option<Vec<_>>>()?,
            "BYMONTHDAY" => dates = value.split(',').map(|day| day.parse::<u32>().ok()).collect::<Option<Vec<_>>>()?,
            "BYMONTH" => month = Some(value.parse::<u32>().ok().filter(|month| (1..=12).contains(month))?),
            "BYSETPOS" => position = Some(value),
            _ => return None,
        }
    }
    let index = |n: &str| INDEXES.iter().find(|(known, _)| *known == n.trim_start_matches('+')).map(|(_, name)| *name);
    let plain = days.iter().all(|(n, _)| n.is_empty());
    let names: Vec<_> = days.iter().map(|(_, name)| *name).collect();
    let everywhere = freq == "YEARLY" && month.unwrap_or(start.month()) != 2;
    let date = match (&dates[..], position) {
        // Other calendars skip a month that is too short, which Microsoft cannot do.
        ([], None) => Some(start.day()).filter(|day| *day < 29 || everywhere),
        ([one], None) => Some(*one).filter(|day| *day < 29 || everywhere),
        // How the last day of short months is written.
        (many, Some("-1")) if many.first() == Some(&28) && many.windows(2).all(|two| two[1] == two[0] + 1) => many.last().copied(),
        _ => None,
    };
    let relative = |kind: &str| {
        let n = match (&days[..], position) {
            ([(n, _)], None) => n,
            (_, Some(n)) if plain => n,
            _ => return None,
        };
        Some(json!({ "type": kind, "interval": every, "daysOfWeek": names, "index": index(n)? }))
    };
    let mut pattern = match freq {
        "DAILY" if days.is_empty() && dates.is_empty() && month.is_none() && position.is_none() => json!({ "type": "daily", "interval": every }),
        "WEEKLY" if plain && dates.is_empty() && month.is_none() && position.is_none() => {
            json!({ "type": "weekly", "interval": every, "daysOfWeek": if names.is_empty() { vec![weekday(start.weekday())] } else { names }, "firstDayOfWeek": first })
        }
        "MONTHLY" if month.is_none() && !days.is_empty() && dates.is_empty() => relative("relativeMonthly")?,
        "MONTHLY" if month.is_none() && days.is_empty() => json!({ "type": "absoluteMonthly", "interval": every, "dayOfMonth": date.filter(|day| (1..=31).contains(day))? }),
        "YEARLY" if !days.is_empty() && dates.is_empty() && month.is_some() => relative("relativeYearly")?,
        "YEARLY" if days.is_empty() => json!({ "type": "absoluteYearly", "interval": every, "dayOfMonth": date.filter(|day| (1..=31).contains(day))? }),
        _ => return None,
    };
    if freq == "YEARLY" {
        pattern["month"] = month.unwrap_or(start.month()).into();
    }
    end["startDate"] = start.date().format(ISO_DAY).to_string().into();
    if let Some(zone) = zone {
        end["recurrenceTimeZone"] = named(zone).into();
    }
    Some(json!({ "pattern": pattern, "range": end }))
}

/// Microsoft knows its own names best.
fn named(zone: Tz) -> &'static str {
    windows_name(zone).unwrap_or(zone.name())
}

/// The event in iCalendar, with its changed dates if it is a series. `None` for what the app cannot show.
pub fn text(item: &Value, name: &str, extra: &Extra) -> Option<String> {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Trinday//Microsoft//EN\r\n");
    let zone = zone(item)?;
    let start = when(item, "start")?;
    let mut lines = vec![];
    if item["recurrence"].is_object() {
        let first = match start {
            Original::Day(day) => day,
            Original::Time(time) => time.with_timezone(&zone).date_naive(),
        };
        lines.push(format!("RRULE:{}", rule(&item["recurrence"], first)?));
        let mut gone = items(item, "cancelledOccurrences").map(|id| occurrence(id.as_str()?, item)).collect::<Option<Vec<_>>>()?;
        gone.sort_by_key(|date| moment(*date, Tz::UTC));
        lines.extend(gone.into_iter().map(|date| format!("EXDATE{}", moment(date, zone))));
    }
    if let Some(mark) = property(item, MARK).filter(|mark| !mark.is_empty()) {
        lines.push(format!("{COPY}:{}", quoted(mark)));
    }
    if item["isOnlineMeeting"] == true && item["onlineMeetingProvider"] == TEAMS && place(item).is_empty() {
        lines.push(format!("{CALL}:teams"));
    }
    date(&mut out, item, name, extra, zone, lines)?;
    let mut changed = items(item, "exceptionOccurrences").map(|one| Some((moment(original(one, item)?, zone), one))).collect::<Option<Vec<_>>>()?;
    // The same event must always give the same text.
    changed.sort_by(|a, b| a.0.cmp(&b.0));
    for (original, one) in changed {
        date(&mut out, one, name, extra, zone, vec![format!("RECURRENCE-ID{original}")])?;
    }
    out.push_str("END:VCALENDAR\r\n");
    Some(out)
}

/// The way into a meeting is shown as the place when there is no other, so people can join from here.
fn place(item: &Value) -> &str {
    let named = string(&item["location"], "displayName");
    if named.is_empty() || item["isOnlineMeeting"] == true && only_teams(named) { string(&item["onlineMeeting"], "joinUrl") } else { named }
}

/// Microsoft names a place "Microsoft Teams Meeting", in the language of the user, when there is no other.
fn only_teams(place: &str) -> bool {
    place.contains("Microsoft Teams") && place.len() < 80 && !place.contains(|c: char| c.is_ascii_digit() || ";,/:".contains(c))
}

/// Up to one reminder, and only before the start.
fn taken(minutes: &[i64]) -> Option<i64> {
    minutes.iter().copied().filter(|minutes| *minutes >= 0).min()
}
fn reminders(item: &Value) -> Vec<i64> {
    let one = item["reminderMinutesBeforeStart"].as_i64().filter(|_| item["isReminderOn"] == true);
    let all: Vec<i64> = property(item, REMINDERS).unwrap_or_default().split(',').filter_map(|one| one.parse().ok()).collect();
    // They count until someone changes the one at Microsoft.
    if !all.is_empty() && taken(&all) == one { all } else { one.into_iter().collect() }
}

fn date(out: &mut String, item: &Value, name: &str, extra: &Extra, zone: Tz, lines: Vec<String>) -> Option<()> {
    let mut add = |line: String| {
        out.push_str(&line);
        out.push_str("\r\n");
    };
    add("BEGIN:VEVENT".into());
    add(format!("UID:{}", escape(name)));
    let updated = DateTime::parse_from_rfc3339(string(item, "lastModifiedDateTime")).map_or(DateTime::UNIX_EPOCH, |time| time.with_timezone(&Utc));
    add(format!("DTSTAMP:{}Z", updated.format(TIME)));
    add(format!("DTSTART{}", moment(when(item, "start")?, zone)));
    if item["end"] != item["start"] {
        add(format!("DTEND{}", moment(when(item, "end")?, zone)));
    }
    lines.into_iter().for_each(&mut add);
    if item["isCancelled"] == true {
        add("STATUS:CANCELLED".into());
    }
    let answer = |status: &Value| match string(status, "response") {
        "accepted" => "ACCEPTED",
        "tentativelyAccepted" => "TENTATIVE",
        "declined" => "DECLINED",
        _ => "NEEDS-ACTION",
    };
    let hosts = extra.main && item["isOrganizer"] != false;
    let host = if hosts { extra.me.clone() } else { address(&item["organizer"]) };
    let guests: Vec<_> = items(item, "attendees").filter(|guest| guest["type"] != "resource" && address(guest) != host && !(extra.main && address(guest) == extra.me)).collect();
    // Who invites can hide the others.
    let invited = extra.main && !hosts && ["accepted", "tentativelyAccepted", "declined", "notResponded"].contains(&string(&item["responseStatus"], "response"));
    if !guests.is_empty() || invited {
        add(format!("ORGANIZER;CN=\"{}\":mailto:{host}", quoted(string(&item["organizer"]["emailAddress"], "name"))));
        if extra.main && !hosts {
            add(format!("ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT={}:mailto:{}", answer(&item["responseStatus"]), extra.me));
        }
        for guest in guests {
            let role = if guest["type"] == "optional" { "OPT-PARTICIPANT" } else { "REQ-PARTICIPANT" };
            add(format!("ATTENDEE;CN=\"{}\";ROLE={role};PARTSTAT={}:mailto:{}", quoted(string(&guest["emailAddress"], "name")), answer(&guest["status"]), address(guest)));
        }
    }
    add(format!("SUMMARY:{}", escape(string(item, "subject"))));
    for (kind, text) in [("LOCATION", place(item)), ("DESCRIPTION", string(&item["body"], "content").trim())] {
        if !text.is_empty() {
            add(format!("{kind}:{}", escape(text)));
        }
    }
    add(format!("TRANSP:{}", if item["showAs"] == "free" { "TRANSPARENT" } else { "OPAQUE" }));
    if ["private", "confidential"].contains(&string(item, "sensitivity")) {
        add("CLASS:PRIVATE".into());
    }
    for minutes in reminders(item) {
        let sign = if minutes > 0 { "-" } else { "" };
        add(format!("BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:-\r\nTRIGGER:{sign}PT{}M\r\nEND:VALARM", minutes.abs()));
    }
    add("END:VEVENT".into());
    Some(())
}

/// A moment of a text, with its time on its own clock.
fn read(property: &Property) -> Option<(NaiveDateTime, Option<Tz>)> {
    let value = property.raw().trim();
    if let Ok(day) = NaiveDate::parse_from_str(value, DAY) {
        return Some((day.and_time(NaiveTime::MIN), None));
    }
    let time = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), TIME).ok()?;
    Some((time, Some(if value.ends_with('Z') { Tz::UTC } else { zone_named(property.param("TZID")?)? })))
}
fn original_of(property: &Property) -> Option<Original> {
    let (time, zone) = read(property)?;
    Some(zone.map_or(Original::Day(time.date()), |zone| Original::Time(utc(time, zone))))
}
fn time(time: NaiveDateTime, zone: Option<Tz>) -> Value {
    json!({ "dateTime": time.format(LOCAL).to_string(), "timeZone": zone.map_or("UTC", named) })
}

/// Everything the app knows about one date, almost in the words of Microsoft: `reminders`, `call`, `mark` and `answer` are ours.
fn fields(date: &Component, me: &str) -> Option<Map<String, Value>> {
    let (start, zone) = read(date.get("DTSTART")?)?;
    let end = match date.get("DTEND") {
        Some(end) => read(end)?,
        None if zone.is_none() => (start + Days::new(1), None),
        None => (start, zone),
    };
    let text = |name: &str| date.get(name).map(Property::text).unwrap_or_default();
    let minutes = |alarm: &Component| {
        let (sign, value) = alarm.value("TRIGGER")?.trim().split_once("PT")?;
        let minutes = value.strip_suffix('M')?.parse::<i64>().ok()?;
        Some(if sign == "-" { minutes } else { -minutes })
    };
    let mut reminders: Vec<_> = date.parts("VALARM").filter_map(minutes).collect();
    reminders.sort_unstable();
    reminders.dedup();
    let host = date.get("ORGANIZER").and_then(Property::mail);
    let mut guests = vec![];
    let mut answer = Value::Null;
    for guest in date.all("ATTENDEE") {
        let Some(mail) = guest.mail() else { continue };
        if mail == me {
            answer = guest.param("PARTSTAT").unwrap_or_default().into();
        } else if host.as_ref() != Some(&mail) {
            let optional = guest.param("ROLE").is_some_and(|role| role == "OPT-PARTICIPANT" || role == "NON-PARTICIPANT");
            guests.push(json!({ "emailAddress": { "address": mail, "name": guest.param("CN").unwrap_or_default() }, "type": if optional { "optional" } else { "required" } }));
        }
    }
    guests.sort_by_key(address);
    let private = date.get("CLASS").is_some_and(|class| !class.raw().trim().eq_ignore_ascii_case("PUBLIC"));
    let mut fields = Map::new();
    let mut set = |name: &str, value: Value| fields.insert(name.into(), value);
    set("subject", text("SUMMARY").into());
    set("location", json!({ "displayName": text("LOCATION") }));
    set("body", json!({ "contentType": "text", "content": text("DESCRIPTION") }));
    set("start", time(start, zone));
    set("end", time(end.0, end.1));
    set("isAllDay", zone.is_none().into());
    set("showAs", if date.is("TRANSP", "TRANSPARENT") { "free" } else { "busy" }.into());
    set("sensitivity", if private { "private" } else { "normal" }.into());
    set("reminders", reminders.into());
    set("attendees", guests.into());
    set("answer", if host.as_deref() == Some(me) { Value::Null } else { answer });
    if date.get("RECURRENCE-ID").is_none() {
        // Microsoft plans a series by its days, so nothing can be added to one.
        if date.get("RDATE").is_some() {
            return None;
        }
        set("recurrence", match date.value("RRULE") {
            Some(rule) => recurrence(rule.trim(), start, zone)?,
            None => Value::Null,
        });
        set("call", date.value(CALL).unwrap_or_default().into());
        set("mark", date.value(COPY).unwrap_or_default().into());
    }
    Some(fields)
}

/// Only what differs. Microsoft keeps the rest, also what the app knows nothing about.
fn differing(was: &Map<String, Value>, is: &Map<String, Value>) -> Map<String, Value> {
    is.iter().filter(|(name, value)| was.get(*name) != Some(value)).map(|(name, value)| (name.clone(), value.clone())).collect()
}

/// In the words of Microsoft, and with what it knows about guests and the app does not show, like rooms.
/// `None` for what cannot be changed from here.
fn spoken(mut changed: Map<String, Value>, item: &Value) -> Option<(Map<String, Value>, Option<&'static str>)> {
    // The way into an online meeting is part of the text there, and the meeting ends without it.
    if changed.contains_key("body") && item["isOnlineMeeting"] == true {
        return None;
    }
    // Microsoft never takes one away again.
    if changed.remove("call").is_some_and(|call| call == "teams") && item["isOnlineMeeting"] != true {
        changed.insert("isOnlineMeeting".into(), true.into());
        changed.insert("onlineMeetingProvider".into(), TEAMS.into());
    }
    let answer = match changed.remove("answer").as_ref().and_then(Value::as_str) {
        Some("ACCEPTED") => Some("accept"),
        Some("TENTATIVE") => Some("tentativelyAccept"),
        Some("DECLINED") => Some("decline"),
        _ => None,
    };
    let link = string(&item["onlineMeeting"], "joinUrl");
    let named = string(&item["location"], "displayName");
    if changed.get("location").is_some_and(|place| [link, named].iter().any(|known| !known.is_empty() && place["displayName"] == *known)) {
        changed.remove("location");
    }
    let mut own = vec![];
    if let Some(all) = changed.remove("reminders") {
        let all: Vec<i64> = all.as_array()?.iter().filter_map(Value::as_i64).collect();
        let one = taken(&all);
        changed.insert("isReminderOn".into(), one.is_some().into());
        if let Some(one) = one {
            changed.insert("reminderMinutesBeforeStart".into(), one.into());
        }
        let more = all.len() > usize::from(one.is_some());
        if more || property(item, REMINDERS).is_some() {
            let all = if more { all.iter().map(i64::to_string).collect::<Vec<_>>().join(",") } else { String::new() };
            own.push(json!({ "id": REMINDERS, "value": all }));
        }
    }
    if let Some(mark) = changed.remove("mark").filter(|mark| mark != "") {
        own.push(json!({ "id": MARK, "value": mark }));
    }
    if !own.is_empty() {
        changed.insert("singleValueExtendedProperties".into(), own.into());
    }
    if let Some(Value::Array(wanted)) = changed.get_mut("attendees") {
        let mut kept: Vec<_> = items(item, "attendees").filter(|guest| guest["type"] == "resource").cloned().collect();
        for guest in wanted.drain(..) {
            kept.push(match items(item, "attendees").find(|known| known["type"] != "resource" && address(known) == address(&guest)) {
                Some(known) => {
                    let mut known = known.clone();
                    known["type"] = guest["type"].clone();
                    known
                }
                None => guest,
            });
        }
        *wanted = kept;
    }
    // A start without its end moves nothing where the other one stays.
    Some((changed, answer))
}

/// How a date is that was never changed.
fn regular(series: &Map<String, Value>, original: Original) -> Option<Map<String, Value>> {
    let parsed = |key: &str| NaiveDateTime::parse_from_str(string(&series[key], "dateTime"), LOCAL).ok();
    let zone = string(&series["start"], "timeZone");
    let length = parsed("end")? - parsed("start")?;
    let (start, zone) = match original {
        Original::Day(day) => (day.and_time(NaiveTime::MIN), None),
        Original::Time(time) => {
            let zone = zone_named(zone)?;
            (time.with_timezone(&zone).naive_local(), Some(zone))
        }
    };
    let mut date = series.clone();
    date.retain(|name, _| !["recurrence", "mark", "call"].contains(&name.as_str()));
    date.insert("start".into(), time(start, zone));
    date.insert("end".into(), time(start + length, zone));
    Some(date)
}

/// Both ends and their kind belong together.
fn with_times(mut changed: Map<String, Value>, is: &Map<String, Value>) -> Map<String, Value> {
    if ["start", "end", "isAllDay"].iter().any(|name| changed.contains_key(*name)) {
        for name in ["start", "end", "isAllDay"] {
            changed.insert(name.into(), is[name].clone());
        }
    }
    changed
}

/// What to send so that Microsoft says the same as `new`. `item` is null for a new event.
/// `None` for what Microsoft cannot say.
pub fn changes(item: &Value, name: &str, extra: &Extra, new: &str) -> Option<Changes> {
    let new = parse(new)?;
    let old = if item.is_null() { None } else { Some(parse(&text(item, name, extra)?)?) };
    let master = |calendar: &Component| calendar.parts("VEVENT").find(|date| date.get("RECURRENCE-ID").is_none()).and_then(|date| fields(date, &extra.me));
    let is = master(&new)?;
    let was = match &old {
        Some(old) => master(old)?,
        None => Map::new(),
    };
    let mut event = with_times(differing(&was, &is), &is);
    if item.is_null() {
        event.retain(|_, value| !(value.is_null() || value == "" || value["displayName"] == "" || value["content"] == "" || value.as_array().is_some_and(Vec::is_empty)));
        // Microsoft would add a reminder by itself.
        event.entry("reminders").or_insert(json!([]));
    }
    let (event, answer) = spoken(event, item)?;

    let gone = |calendar: &Component| {
        let master = calendar.parts("VEVENT").find(|date| date.get("RECURRENCE-ID").is_none());
        let listed = master.into_iter().flat_map(|master| master.all("EXDATE")).filter_map(original_of);
        let cancelled = calendar.parts("VEVENT").filter(|date| date.is("STATUS", "CANCELLED")).filter_map(|date| original_of(date.get("RECURRENCE-ID")?));
        listed.chain(cancelled).collect::<Vec<_>>()
    };
    let own = |calendar: &Component| {
        let dates = calendar.parts("VEVENT").filter(|date| date.get("RECURRENCE-ID").is_some() && !date.is("STATUS", "CANCELLED"));
        dates.map(|date| Some((original_of(date.get("RECURRENCE-ID")?)?, fields(date, &extra.me)?))).collect::<Option<Vec<_>>>()
    };
    let (off, off_before) = (gone(&new), old.as_ref().map(gone).unwrap_or_default());
    let (changed, before) = (own(&new)?, old.as_ref().map_or(Some(vec![]), own)?);
    let known = |at: Original| items(item, "exceptionOccurrences").find(|one| original(one, item) == Some(at));
    let id = |at: Original| known(at).map(|one| string(one, "id").to_owned());

    let mut dates = vec![];
    for at in off.iter().filter(|at| !off_before.contains(at)) {
        dates.push(Single { original: *at, id: id(*at), gone: true, loose: true, event: Map::new(), answer: None });
    }
    let mut compare = |at: Original, wanted: &Map<String, Value>, loose: bool| -> Option<()> {
        let was = match before.iter().find(|(known, _)| *known == at) {
            Some((_, fields)) => fields.clone(),
            None => regular(&is, at)?,
        };
        let (event, answer) = spoken(with_times(differing(&was, wanted), wanted), known(at).unwrap_or(item))?;
        if !event.is_empty() || answer.is_some() {
            dates.push(Single { original: at, id: id(at), gone: false, loose, event, answer });
        }
        Some(())
    };
    for (at, wanted) in &changed {
        compare(*at, wanted, false)?;
    }
    // One that is like its series again.
    for (at, _) in before.iter().filter(|(at, _)| !off.contains(at) && !changed.iter().any(|(known, _)| known == at)) {
        if is["recurrence"].is_object() {
            compare(*at, &regular(&is, *at)?, true)?;
        }
    }
    let revived = off_before.iter().any(|at| !off.contains(at));
    Some(Changes { event, answer, dates, revived })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, TIME).unwrap()
    }

    #[test]
    fn rules_come_back_as_they_were() {
        let monday = start("20270111T100000");
        for known in [
            "FREQ=DAILY", "FREQ=DAILY;INTERVAL=3;COUNT=5", "FREQ=WEEKLY", "FREQ=WEEKLY;BYDAY=MO,WE,FR", "FREQ=WEEKLY;INTERVAL=2;WKST=SU",
            "FREQ=MONTHLY", "FREQ=MONTHLY;BYDAY=2MO", "FREQ=MONTHLY;BYDAY=-1FR", "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1", "FREQ=YEARLY", "FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU", "FREQ=WEEKLY;UNTIL=20270301",
        ] {
            let there = recurrence(known, monday, Some(Tz::Europe__Berlin)).unwrap_or_else(|| panic!("{known}"));
            assert_eq!(rule(&there, monday.date()).as_deref(), Some(known));
        }
    }

    #[test]
    fn rules_without_words_at_microsoft_are_refused() {
        let monday = start("20270111T100000");
        for unknown in ["FREQ=HOURLY", "FREQ=DAILY;BYDAY=MO", "FREQ=MONTHLY;BYMONTHDAY=1,15", "FREQ=MONTHLY;BYMONTHDAY=-1", "FREQ=YEARLY;BYWEEKNO=3", "FREQ=MONTHLY;BYMONTHDAY=31", "FREQ=WEEKLY;COUNT=0"] {
            assert_eq!(recurrence(unknown, monday, Some(Tz::UTC)), None, "{unknown}");
        }
    }

    #[test]
    fn short_months_are_not_filled_up() {
        let zone = Some(Tz::Europe__Berlin);
        assert_eq!(recurrence("FREQ=MONTHLY", start("20270131T100000"), zone), None);
        assert_eq!(recurrence("FREQ=YEARLY", start("20280229T100000"), zone), None);
        let last = start("20271231T100000");
        assert_eq!(rule(&recurrence("FREQ=YEARLY", last, zone).unwrap(), last.date()).as_deref(), Some("FREQ=YEARLY"));
    }

    #[test]
    fn every_zone_has_a_name_that_microsoft_knows() {
        assert_eq!((named(Tz::Europe__Vienna), named(Tz::Europe__Dublin), named(Tz::Africa__Nairobi)), ("W. Europe Standard Time", "GMT Standard Time", "E. Africa Standard Time"));
        assert_eq!(zone_named("Egypt Standard Time"), Some(Tz::Africa__Cairo));
    }

    #[test]
    fn the_last_day_counts_on_the_clock_of_the_event() {
        let last = |until: &str, at: &str| recurrence(&format!("FREQ=DAILY;UNTIL={until}"), start(at), Some(Tz::Europe__Berlin)).unwrap()["range"]["endDate"].clone();
        assert_eq!(last("20270115T090000Z", "20270111T100000"), "2027-01-15");
        assert_eq!(last("20270115T085959Z", "20270111T100000"), "2027-01-14");
        assert_eq!(last("20270114T233000Z", "20270111T003000"), "2027-01-15");
    }

    #[test]
    fn whole_days_stay_whole() {
        let item = json!({
            "isAllDay": true, "subject": "Urlaub", "originalStartTimeZone": "W. Europe Standard Time",
            "start": { "dateTime": "2027-07-01T00:00:00.0000000", "timeZone": "UTC" }, "end": { "dateTime": "2027-07-03T00:00:00.0000000", "timeZone": "UTC" }
        });
        let raw = text(&item, "x", &Extra::default()).unwrap();
        assert!(raw.contains("DTSTART;VALUE=DATE:20270701\r\nDTEND;VALUE=DATE:20270703\r\n"), "{raw}");
        assert_eq!(changes(&item, "x", &Extra::default(), &raw), Some(Changes::default()));
    }

    #[test]
    fn more_reminders_than_microsoft_takes_are_kept() {
        let raw = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20270111T100000Z\r\nDTEND:20270111T110000Z\r\nBEGIN:VALARM\r\nTRIGGER:-PT60M\r\nEND:VALARM\r\nBEGIN:VALARM\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let made = changes(&Value::Null, "x", &Extra::default(), raw).unwrap().event;
        assert_eq!((&made["isReminderOn"], &made["reminderMinutesBeforeStart"]), (&json!(true), &json!(10)));
        assert_eq!(made["singleValueExtendedProperties"], json!([{ "id": REMINDERS, "value": "10,60" }]));
        assert_eq!(reminders(&Value::Object(made)), [10, 60]);
    }
}
