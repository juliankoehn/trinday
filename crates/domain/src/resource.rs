//! Reads and changes one resource of a CalDAV server: an event with all its dates (RFC 5545, RFC 4791).
//! What the app does not know stays in the text as it was.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeDelta, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use uuid::Uuid;

use crate::event::{Details, Error, Event, Exception, Lock, Text, When, valid_color, validate};
use crate::guests::{Answer, Guest, Owner, Person, only_answers, plain_name, regular, valid_email};
use crate::ical::{CALL, COPY, DAY, Lines, TIME, Zones, attendee, escape, host, is_utc, moment, partstat, role, series, single, stamp, trigger};
use crate::meeting::Call;
use crate::recur::{Series, Until, to_local, to_utc};

pub enum Reading {
    Event(Box<Event>),
    /// Holds no event, or a cancelled one.
    Nothing,
    /// Holds an event that the app cannot show.
    Unreadable,
}

pub fn read(text: &str, id: Uuid, calendar_id: Uuid, owner: &Owner) -> Reading {
    let Some(calendar) = parse(text) else { return Reading::Unreadable };
    match (Reader { calendar: &calendar, owner }).event(id, calendar_id) {
        Ok(Some(event)) => Reading::Event(Box::new(event)),
        Ok(None) => Reading::Nothing,
        Err(_) => Reading::Unreadable,
    }
}

/// The resource for `event`. With `raw`, the text it had so far, only what differs is changed.
/// Without `uid` it keeps the one it has.
pub fn write(event: &Event, raw: Option<&str>, uid: Option<&str>, owner: &Owner, now: DateTime<Utc>) -> Result<String, Error> {
    validate(event)?;
    if event.locked == Some(Lock::Copy) {
        // Whatever became of it there, it is written as it should be.
        let known = raw.and_then(parse);
        let name = known.as_ref().and_then(|known| known.parts("VEVENT").next()?.value("UID"));
        let base = known.as_ref().and_then(|calendar| Reader { calendar, owner }.event(event.id, event.calendar_id).ok()?);
        return match (raw, base) {
            (Some(raw), Some(base)) if uid.is_none() && base.locked == event.locked && base.details.color == event.details.color && same_content(&base, event) => Ok(raw.to_owned()),
            _ => single(event, uid.or(name).unwrap_or(&event.id.to_string()), owner, now),
        };
    }
    let Some(raw) = raw else { return single(event, uid.unwrap_or(&event.id.to_string()), owner, now) };
    let mut calendar = parse(raw).ok_or(Error::InvalidTime)?;
    let base = Reader { calendar: &calendar, owner }.event(event.id, event.calendar_id)?.ok_or(Error::InvalidTime)?;
    // Colours exist only here, also for what nobody may change.
    let named = uid.is_none_or(|uid| calendar.parts("VEVENT").all(|date| date.value("UID") == Some(uid)));
    // What nobody may change here can only differ because an older version read it differently.
    let foreign = matches!(event.locked, Some(Lock::Guests | Lock::Format | Lock::Foreign));
    if named && event.task.is_none() && (foreign || same_content(&base, event)) {
        return Ok(raw.to_owned());
    }
    if base.locked == Some(Lock::Invitation) && named && only_answers(&base, event) {
        answer(&mut calendar, &base, event, owner, now)?;
        let mut out = Lines::default();
        calendar.write(&mut out);
        return Ok(out.0);
    }
    if base.locked.is_some() || event.task.is_some() {
        return Err(Error::InvalidMark);
    }
    let mut changed = patch(&mut calendar, &base, event, owner, now)?;
    for date in calendar.dates_mut() {
        if let Some(uid) = uid.filter(|uid| date.value("UID") != Some(uid)) {
            date.set("UID", "", uid);
            changed = true;
        }
    }
    if !changed {
        return Ok(raw.to_owned());
    }
    add_zones(&mut calendar, event, now);
    let mut out = Lines::default();
    calendar.write(&mut out);
    Ok(out.0)
}

/// What a provider gets to see of it.
fn plain(details: &Details) -> Details {
    let mut guests = details.guests.clone();
    guests.sort_by(|a, b| a.email.expose().cmp(b.email.expose()));
    Details { color: None, guests, reminders: BTreeSet::from_iter(details.reminders.clone()).into_iter().collect(), ..details.clone() }
}

/// Whether a date only differs from its series in what exists only here.
fn only_local(event: &Event, exception: &Exception) -> bool {
    exception.details.as_ref().is_some_and(|own| regular(event, &exception.original).is_some_and(|regular| plain(own) == plain(&regular)))
}

/// Whether two versions of an event say the same to a provider.
pub fn same_content(a: &Event, b: &Event) -> bool {
    let exceptions = |event: &Event| -> BTreeMap<String, Option<Details>> {
        let sent = event.exceptions.iter().filter(|e| !only_local(event, e));
        sent.map(|e| (e.original.clone(), e.details.as_ref().map(plain))).collect()
    };
    plain(&a.details) == plain(&b.details) && a.rule == b.rule && a.call == b.call && exceptions(a) == exceptions(b)
}

/// Colours exist only in the app, so an event keeps the ones it has here.
pub fn with_local(mut event: Event, mine: &Event) -> Event {
    event.details.color.clone_from(&mine.details.color);
    for exception in &mut event.exceptions {
        let known = mine.exceptions.iter().find(|known| known.original == exception.original);
        let color = known.and_then(|known| known.details.as_ref()).map_or(&mine.details.color, |details| &details.color);
        if let Some(details) = &mut exception.details {
            details.color.clone_from(color);
        }
    }
    if event.details.when == mine.details.when && event.rule == mine.rule {
        for own in mine.exceptions.iter().filter(|own| only_local(mine, own)) {
            if event.exceptions.iter().any(|known| known.original == own.original) {
                continue;
            }
            let color = own.details.as_ref().and_then(|details| details.color.clone());
            let details = regular(&event, &own.original).map(|details| Details { color, ..details });
            event.exceptions.push(Exception { original: own.original.clone(), details });
        }
        event.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
    }
    event
}

pub struct Property {
    name: String,
    /// As in the text, with the leading semicolon.
    params: String,
    value: String,
}

impl Property {
    pub fn param(&self, name: &str) -> Option<&str> {
        split(&self.params, ';').into_iter().find_map(|param| {
            let (key, value) = param.split_once('=')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim_matches('"'))
        })
    }

    fn set_param(&mut self, name: &str, value: Option<&str>) {
        let kept = split(&self.params, ';').into_iter().filter(|param| !param.is_empty() && !param.split('=').next().unwrap_or_default().eq_ignore_ascii_case(name));
        self.params = kept.map(str::to_owned).chain(value.map(|value| format!("{name}={value}"))).map(|param| format!(";{param}")).collect();
    }
    /// As in the text.
    pub fn raw(&self) -> &str {
        &self.value
    }
    /// The whole line, without breaks.
    pub fn line(&self) -> String {
        format!("{}{}:{}", self.name, self.params, self.value)
    }
    pub fn mail(&self) -> Option<String> {
        let value = self.value.trim().to_lowercase();
        // Some servers name people by a path and add the address.
        let found = value.strip_prefix("mailto:").map(str::to_owned).or_else(|| self.param("EMAIL").map(str::to_lowercase));
        found.map(|email| email.trim().to_owned()).filter(|email| valid_email(email))
    }
    fn is_of(&self, owner: &Owner) -> bool {
        let value = self.value.trim().to_lowercase();
        let value = value.strip_prefix("mailto:").unwrap_or(&value);
        owner.addresses.iter().any(|own| own == value) || self.mail().is_some_and(|mail| owner.addresses.contains(&mail))
    }
    pub(crate) fn answer(&self) -> Answer {
        match self.param("PARTSTAT").unwrap_or_default().to_ascii_uppercase().as_str() {
            "ACCEPTED" => Answer::Accepted,
            "TENTATIVE" => Answer::Tentative,
            "DECLINED" => Answer::Declined,
            _ => Answer::Open,
        }
    }
    fn is_optional(&self) -> bool {
        self.param("ROLE").is_some_and(|role| ["OPT-PARTICIPANT", "NON-PARTICIPANT"].iter().any(|name| role.eq_ignore_ascii_case(name)))
    }
    fn name(&self) -> Text {
        Text::from(plain_name(self.param("CN").unwrap_or_default()).as_str())
    }

    pub fn text(&self) -> String {
        let (mut out, mut chars) = (String::new(), self.value.chars());
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n' | 'N') => out.push('\n'),
                    Some(c) => out.push(c),
                    None => {}
                },
                '\0' => {}
                c => out.push(c),
            }
        }
        out
    }
}

enum Item {
    Property(Property),
    Component(Component),
}

/// A part of an iCalendar text.
pub struct Component {
    name: String,
    items: Vec<Item>,
}

/// Splits outside of quotes.
fn split(text: &str, at: char) -> Vec<&str> {
    let (mut quoted, mut start, mut parts) = (false, 0, vec![]);
    for (index, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == at && !quoted {
            parts.push(&text[start..index]);
            start = index + c.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

pub fn parse(text: &str) -> Option<Component> {
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut open: Vec<Component> = vec![];
    for line in text.split('\n').filter(|line| !line.trim().is_empty()) {
        let head = split(line, ':')[0];
        let value = line.get(head.len() + 1..)?;
        let name = split(head, ';')[0];
        let params = &head[name.len()..];
        let name = name.to_ascii_uppercase();
        match name.as_str() {
            // No calendar nests this deep.
            "BEGIN" if open.len() < 8 => open.push(Component { name: value.trim().to_ascii_uppercase(), items: vec![] }),
            "END" => {
                let done = open.pop().filter(|done| done.name == value.trim().to_ascii_uppercase())?;
                match open.last_mut() {
                    Some(parent) => parent.items.push(Item::Component(done)),
                    None => return (done.name == "VCALENDAR").then_some(done),
                }
            }
            "BEGIN" => return None,
            _ => open.last_mut()?.items.push(Item::Property(Property { name, params: params.to_owned(), value: value.to_owned() })),
        }
    }
    None
}

impl Component {
    fn write(&self, out: &mut Lines) {
        out.add("BEGIN", &self.name);
        for item in &self.items {
            match item {
                Item::Property(p) => out.add(&format!("{}{}", p.name, p.params), &p.value),
                Item::Component(c) => c.write(out),
            }
        }
        out.add("END", &self.name);
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Property> {
        self.items.iter().filter_map(move |item| match item {
            Item::Property(p) if p.name == name => Some(p),
            _ => None,
        })
    }
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.items.iter().find_map(|item| match item {
            Item::Property(p) if p.name == name => Some(p),
            _ => None,
        })
    }
    pub fn value(&self, name: &str) -> Option<&str> {
        self.get(name).map(|p| p.value.as_str())
    }
    pub fn is(&self, name: &str, value: &str) -> bool {
        self.value(name).is_some_and(|found| found.trim().eq_ignore_ascii_case(value))
    }
    pub fn parts<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Component> {
        self.items.iter().filter_map(move |item| match item {
            Item::Component(c) if c.name == name => Some(c),
            _ => None,
        })
    }
    fn dates_mut(&mut self) -> impl Iterator<Item = &mut Component> {
        self.items.iter_mut().filter_map(|item| match item {
            Item::Component(c) if c.name == "VEVENT" => Some(c),
            _ => None,
        })
    }

    fn remove(&mut self, name: &str) {
        self.items.retain(|item| !matches!(item, Item::Property(p) if p.name == name));
    }
    /// Replaces the property where it stands. New ones go before the parts inside.
    fn set(&mut self, name: &str, params: &str, value: &str) {
        let new = Item::Property(Property { name: name.into(), params: params.into(), value: value.into() });
        let at = self.items.iter().position(|item| matches!(item, Item::Property(p) if p.name == name));
        self.remove(name);
        let end = self.items.iter().position(|item| matches!(item, Item::Component(_))).unwrap_or(self.items.len());
        self.items.insert(at.unwrap_or(end).min(end), new);
    }
    fn add(&mut self, name: &str, params: &str, value: &str) {
        let end = self.items.iter().position(|item| matches!(item, Item::Component(_))).unwrap_or(self.items.len());
        self.items.insert(end, Item::Property(Property { name: name.into(), params: params.into(), value: value.into() }));
    }
    fn set_text(&mut self, name: &str, text: &str) {
        if text.is_empty() { self.remove(name) } else { self.set(name, "", &escape(text)) }
    }
    /// Says that this is a newer version. Servers tell guests about a new revision, so private changes are none.
    fn touch(&mut self, now: DateTime<Utc>, revision: bool) {
        if revision {
            let sequence = self.value("SEQUENCE").and_then(|n| n.trim().parse::<u32>().ok()).unwrap_or(0);
            self.set("SEQUENCE", "", &(sequence.saturating_add(1)).to_string());
        }
        self.set("DTSTAMP", "", &stamp(now));
        self.set("LAST-MODIFIED", "", &stamp(now));
    }
    fn copy(&self) -> Self {
        let items = self.items.iter().map(|item| match item {
            Item::Property(p) => Item::Property(Property { name: p.name.clone(), params: p.params.clone(), value: p.value.clone() }),
            Item::Component(c) => Item::Component(c.copy()),
        });
        Self { name: self.name.clone(), items: items.collect() }
    }
}

enum Moment {
    Day(NaiveDate),
    Time(NaiveDateTime, String),
}

/// The user and the calendar a copy was made for. Someone who duplicates a copy gets an event with another name, and that is theirs.
fn made_for<'a>(mark: &'a str, name: &str) -> Option<(&'a str, Uuid)> {
    let (user, rest) = mark.split_once('/')?;
    let (calendar, of) = rest.split_once('/')?;
    (of == name).then_some(())?;
    Some((user, calendar.parse().ok()?))
}

struct Reader<'a> {
    calendar: &'a Component,
    owner: &'a Owner,
}

impl Reader<'_> {
    fn event(&self, id: Uuid, calendar_id: Uuid) -> Result<Option<Event>, Error> {
        let (changed, masters): (Vec<_>, Vec<_>) = self.calendar.parts("VEVENT").partition(|date| date.get("RECURRENCE-ID").is_some());
        // Someone invited to single dates of a series gets only those.
        let Some(master) = masters.first().or(changed.first()) else { return Ok(None) };
        if masters.first().is_some_and(|master| master.is("STATUS", "CANCELLED")) {
            return Ok(None);
        }
        let (mut details, mut locked) = self.details(master)?;
        // Answers change nothing else, so they work whatever else the event holds.
        let mut lock = |found: Option<Lock>| locked = if found == Some(Lock::Invitation) { found } else { locked.or(found) };
        if masters.len() > 1 {
            lock(Some(Lock::Format));
        }
        if masters.is_empty() {
            lock(Some(Lock::Format));
            details.when = details.when.starting(self.original(changed[0], &details.when)?);
        }

        let mut rules = master.all("RRULE");
        let mut rule = rules.next().filter(|_| !masters.is_empty()).map(|rule| self.rule(&rule.value, &details.when)).transpose()?;
        if rules.next().is_some() {
            return Err(Error::InvalidRule);
        }
        let mut exceptions = BTreeMap::new();
        for added in master.all("RDATE") {
            lock(Some(Lock::Format));
            for value in added.value.split(',') {
                let start = self.wall(self.moment(added, value)?, &details.when)?;
                exceptions.insert(details.when.key(start), Some(Details { when: details.when.starting(start), ..details.clone() }));
            }
        }
        for cancelled in master.all("EXDATE") {
            for value in cancelled.value.split(',').filter(|value| !value.trim().is_empty()) {
                let start = self.wall(self.moment(cancelled, value)?, &details.when)?;
                exceptions.insert(details.when.key(start), None);
            }
        }
        for date in &changed {
            let key = details.when.key(self.original(date, &details.when)?);
            if date.get("RECURRENCE-ID").and_then(|p| p.param("RANGE")).is_some() {
                lock(Some(Lock::Format));
            }
            let own = if date.is("STATUS", "CANCELLED") {
                None
            } else {
                let (own, found) = self.details(date)?;
                lock(found);
                Some(own)
            };
            exceptions.insert(key, own);
        }
        if rule.is_none() && !exceptions.is_empty() {
            rule = Some("FREQ=DAILY;COUNT=1".into());
        }
        if let Some(rule) = &rule {
            // Others count the start as a date, also when the rule leaves it out.
            let start = details.when.start();
            if Series::new(&details.when, rule)?.starts().next() != Some(start) {
                lock(Some(Lock::Format));
                exceptions.entry(details.when.key(start)).or_insert_with(|| Some(details.clone()));
            }
        }
        let exceptions = exceptions.into_iter().map(|(original, details)| Exception { original, details }).collect();
        if masters.len() > 1 {
            locked = Some(Lock::Format);
        }
        // Someone may have made a real event of a copy.
        let plain = ["ORGANIZER", "ATTENDEE", "RRULE"].iter().all(|name| master.get(name).is_none());
        if let Some((user, calendar)) = master.value(COPY).filter(|_| plain).and_then(|mark| made_for(mark, master.value("UID")?)) {
            // The same calendar can be in two accounts, and only one of them looks after its copies.
            let elsewhere = calendar != calendar_id && self.owner.calendars.contains(&calendar);
            locked = Some(if user == self.owner.mark && !elsewhere { Lock::Copy } else { Lock::Foreign });
            details.color = master.value("COLOR").map(str::trim).filter(|color| valid_color(color)).map(str::to_owned);
        }
        let organizer = master.get("ORGANIZER").filter(|organizer| !organizer.is_of(self.owner) && matches!(locked, Some(Lock::Invitation | Lock::Guests)));
        let organizer = organizer.map(|organizer| Person { email: Text::from(organizer.mail().unwrap_or_default().as_str()), name: organizer.name() });
        let call = master.value(CALL).and_then(|name| Call::named(name.trim())).filter(|_| locked.is_none() && details.location.expose().is_empty());
        let event = Event { id, calendar_id, details, rule, exceptions, task: None, locked, organizer, call, version: 0 };
        validate(&event)?;
        Ok(Some(event))
    }

    fn details(&self, date: &Component) -> Result<(Details, Option<Lock>), Error> {
        let mut cut = false;
        let mut text = |name: &str, max: usize| {
            let text = date.get(name).map(Property::text).unwrap_or_default();
            cut |= text.chars().count() > max;
            Text::from(text.chars().take(max).collect::<String>().as_str())
        };
        let (title, location, notes) = (text("SUMMARY", 1000), text("LOCATION", 1000), text("DESCRIPTION", 20_000));
        let mut reminders = vec![];
        for minutes in date.parts("VALARM").filter_map(minutes) {
            if !reminders.contains(&minutes) {
                reminders.push(minutes);
            }
        }
        cut |= reminders.len() > 10;
        reminders.truncate(10);
        let organizer = date.get("ORGANIZER");
        let hosts = organizer.is_some_and(|organizer| organizer.is_of(self.owner));
        let own = date.all("ATTENDEE").find(|attendee| attendee.is_of(self.owner));
        let mut guests: Vec<Guest> = vec![];
        for attendee in date.all("ATTENDEE").filter(|attendee| !attendee.is_of(self.owner)) {
            let Some(email) = attendee.mail() else {
                cut = true;
                continue;
            };
            if organizer.and_then(Property::mail).as_ref() == Some(&email) || guests.iter().any(|guest| guest.email.expose() == email) {
                continue;
            }
            guests.push(Guest { email: email.as_str().into(), name: attendee.name(), optional: attendee.is_optional(), answer: attendee.answer() });
        }
        cut |= guests.len() > 200;
        guests.truncate(200);
        let invited = own.filter(|_| organizer.is_some() && !hosts);
        let lock = match invited {
            Some(_) => Some(Lock::Invitation),
            None if !hosts && date.get("ATTENDEE").is_some() => Some(Lock::Guests),
            None => cut.then_some(Lock::Format),
        };
        let details = Details {
            title,
            location,
            notes,
            reminders,
            color: None,
            free: date.is("TRANSP", "TRANSPARENT"),
            private: date.is("CLASS", "PRIVATE") || date.is("CLASS", "CONFIDENTIAL"),
            guests,
            answer: invited.map(Property::answer),
            when: self.when(date)?,
        };
        details.validate()?;
        Ok((details, lock))
    }

    fn when(&self, date: &Component) -> Result<When, Error> {
        let start = date.get("DTSTART").ok_or(Error::InvalidTime)?;
        let end = date.get("DTEND").map(|end| self.moment(end, &end.value)).transpose()?;
        let length = date.value("DURATION").map(|value| duration(value).ok_or(Error::InvalidTime)).transpose()?;
        Ok(match self.moment(start, &start.value)? {
            Moment::Day(start) => {
                let end = match end {
                    Some(Moment::Day(end)) => end,
                    Some(Moment::Time(end, _)) => end.date(),
                    None => start + length.unwrap_or_default(),
                };
                // Some programs write the last day instead of the one after it.
                When::AllDay { start, end: end.max(start + TimeDelta::days(1)) }
            }
            Moment::Time(start, tz) => {
                let when = When::Timed { start, end: start, tz: tz.clone() };
                let end = match end {
                    Some(end) => self.wall(end, &when)?,
                    None => whole_minutes(start + length.unwrap_or_default()),
                };
                When::Timed { start, end: end.max(start), tz }
            }
        })
    }

    fn original(&self, date: &Component, when: &When) -> Result<NaiveDateTime, Error> {
        let original = date.get("RECURRENCE-ID").ok_or(Error::InvalidTime)?;
        self.wall(self.moment(original, &original.value)?, when)
    }

    /// On the clock of the zone that `when` uses.
    fn wall(&self, moment: Moment, when: &When) -> Result<NaiveDateTime, Error> {
        Ok(match (moment, when.zone()?) {
            (Moment::Day(day), Some(_)) => day.and_time(when.start().time()),
            (Moment::Day(day), None) => day.and_time(NaiveTime::MIN),
            (Moment::Time(time, _), None) => time.date().and_time(NaiveTime::MIN),
            (Moment::Time(time, from), Some(to)) => {
                let from: Tz = from.parse().map_err(|_| Error::UnknownZone)?;
                if from == to { time } else { to_local(to_utc(time, from), to) }
            }
        })
    }

    fn moment(&self, property: &Property, value: &str) -> Result<Moment, Error> {
        let value = value.trim();
        if let Ok(day) = NaiveDate::parse_from_str(value, DAY) {
            return Ok(Moment::Day(day));
        }
        let time = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), TIME).map_err(|_| Error::InvalidTime)?;
        let tz = match property.param("TZID") {
            _ if value.ends_with('Z') => "UTC".into(),
            Some(name) => self.zone(name).ok_or(Error::UnknownZone)?,
            None => self.owner.tz.clone(),
        };
        Ok(Moment::Time(whole_minutes(time), tz))
    }

    /// The name that the time zone database has for a zone of the file.
    fn zone(&self, name: &str) -> Option<String> {
        let known = |name: &str| name.parse::<Tz>().ok().map(|_| name.to_owned());
        // Some programs put their own name in front, like `/example.org/Europe/Berlin`.
        let parts: Vec<_> = name.split('/').collect();
        let tail = (0..parts.len()).find_map(|from| known(&parts[from..].join("/")).filter(|_| from == 0 || parts.len() - from > 1));
        if tail.is_some() {
            return tail;
        }
        if let Some((_, zone)) = WINDOWS.iter().find(|(windows, _)| windows.eq_ignore_ascii_case(name)) {
            return known(zone);
        }
        let described = self.calendar.parts("VTIMEZONE").find(|zone| zone.value("TZID") == Some(name))?;
        if let Some(zone) = described.value("X-LIC-LOCATION").and_then(known) {
            return Some(zone);
        }
        let offset = |kind| described.parts(kind).filter_map(|part| part.value("TZOFFSETTO")).last().and_then(seconds);
        let (standard, summer) = (offset("STANDARD").or(offset("DAYLIGHT"))?, offset("DAYLIGHT"));
        // On which half of the earth winter begins at the end of the year.
        let begins = described.parts("STANDARD").last().and_then(|part| {
            let rule = part.value("RRULE").and_then(|rule| rule.split(';').find_map(|part| part.strip_prefix("BYMONTH=")?.parse::<u32>().ok()));
            rule.or_else(|| part.value("DTSTART")?.get(4..6)?.parse().ok())
        });
        let summer = summer.unwrap_or(standard);
        let wanted = if begins.is_none_or(|month| month > 6) { (standard, summer) } else { (summer, standard) };
        let same = |zone: &&str| {
            let Ok(tz) = zone.parse::<Tz>() else { return false };
            let at = |month| tz.offset_from_utc_datetime(&NaiveDate::from_ymd_opt(YEAR, month, 1).unwrap_or_default().and_time(NaiveTime::MIN)).fix().local_minus_utc();
            (at(1), at(7)) == wanted
        };
        WINDOWS.iter().map(|(_, zone)| *zone).find(same).map(Into::into)
    }

    /// In the form the app uses: an end at the last second of a day is that day.
    fn rule(&self, rule: &str, when: &When) -> Result<String, Error> {
        let parts = rule.trim().trim_end_matches(';').split(';').map(|part| {
            let part = part.to_ascii_uppercase();
            let Some(until) = part.strip_prefix("UNTIL=") else { return Ok(part) };
            let last = Until::parse(until, when)?;
            Ok(format!("UNTIL={}", match &last {
                Until::Time(time) if time.num_seconds_from_midnight() == 86_399 => time.format(DAY).to_string(),
                last => last.write(when)?,
            }))
        });
        Ok(parts.collect::<Result<Vec<_>, Error>>()?.join(";"))
    }
}

/// Offsets are compared in a fixed year, so the answer never depends on the day it is asked.
const YEAR: i32 = 2026;

fn whole_minutes(time: NaiveDateTime) -> NaiveDateTime {
    time - TimeDelta::seconds(time.second().into())
}

fn seconds(offset: &str) -> Option<i32> {
    let (sign, digits) = (if offset.starts_with('-') { -1 } else { 1 }, offset.trim().trim_start_matches(['+', '-']));
    let part = |from: usize| digits.get(from..from + 2).map_or(Some(0), |two| two.parse::<i32>().ok());
    Some(sign * (part(0)? * 3600 + part(2)? * 60 + part(4)?))
}

fn duration(value: &str) -> Option<TimeDelta> {
    let value = value.trim();
    let (sign, rest) = value.strip_prefix('-').map_or((1, value.trim_start_matches('+')), |rest| (-1, rest));
    let (mut total, mut number) = (0i64, String::new());
    for c in rest.strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' if number.len() < 9 => {
                number.push(c);
                continue;
            }
            'T' if number.is_empty() => continue,
            'W' => 604_800,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        total += std::mem::take(&mut number).parse::<i64>().ok()? * unit;
    }
    number.is_empty().then(|| TimeDelta::seconds(sign * total))
}

/// Minutes before the start, when an alarm is of the kind the app knows.
fn minutes(alarm: &Component) -> Option<i32> {
    let trigger = alarm.get("TRIGGER")?;
    if trigger.param("RELATED").is_some_and(|end| end.eq_ignore_ascii_case("END")) || alarm.is("ACTION", "NONE") {
        return None;
    }
    let before = -duration(&trigger.value)?.num_seconds();
    let minutes = i32::try_from(before / 60).ok().filter(|_| before % 60 == 0)?;
    crate::valid_reminders(&[minutes]).then_some(minutes)
}

/// Writes only the user's own answers.
fn answer(calendar: &mut Component, base: &Event, event: &Event, owner: &Owner, now: DateTime<Utc>) -> Result<(), Error> {
    let when = &base.details.when;
    let set = |date: &mut Component, answer: Option<Answer>| {
        let own = date.items.iter_mut().find_map(|item| match item {
            Item::Property(p) if p.name == "ATTENDEE" && p.is_of(owner) => Some(p),
            _ => None,
        });
        if let (Some(own), Some(answer)) = (own, answer)
            && own.answer() != answer
        {
            own.set_param("PARTSTAT", Some(partstat(answer)));
            own.set_param("RSVP", None);
            date.set("DTSTAMP", "", &stamp(now));
        }
    };
    let own = |event: &Event, original: &str| event.exceptions.iter().find(|e| e.original == original).and_then(|e| e.details.as_ref()).and_then(|details| details.answer);
    let master = calendar.parts("VEVENT").find(|date| date.get("RECURRENCE-ID").is_none()).map(Component::copy);
    let reader = Reader { calendar, owner };
    let mut keys = vec![];
    for date in calendar.parts("VEVENT") {
        keys.push(date.get("RECURRENCE-ID").map(|_| reader.original(date, when).map(|start| when.key(start))).transpose()?);
    }
    for (date, key) in calendar.dates_mut().zip(&keys) {
        set(date, key.as_ref().map_or(event.details.answer, |key| own(event, key)));
    }
    for exception in &event.exceptions {
        let (Some(details), Some(master)) = (&exception.details, &master) else { continue };
        let known = keys.iter().flatten().any(|key| *key == exception.original);
        if known || only_local(event, exception) || base.exceptions.iter().any(|e| e.original == exception.original) && own(base, &exception.original) == details.answer {
            continue;
        }
        let mut date = single_date(master);
        write_details(&mut date, Some(&base.details), &Details { when: details.when.clone(), ..base.details.clone() }, Some(&details.when), owner)?;
        let (params, value) = moment(when.parse_key(&exception.original)?, when);
        date.set("RECURRENCE-ID", &params, &value);
        set(&mut date, details.answer);
        calendar.items.push(Item::Component(date));
    }
    Ok(())
}

/// A copy of the series to become one of its dates.
fn single_date(master: &Component) -> Component {
    let mut date = master.copy();
    for name in ["RRULE", "EXDATE", "RDATE", "RECURRENCE-ID", CALL] {
        date.remove(name);
    }
    date
}

fn patch(calendar: &mut Component, base: &Event, event: &Event, owner: &Owner, now: DateTime<Utc>) -> Result<bool, Error> {
    if same_content(base, event) {
        return Ok(false);
    }
    let when = &event.details.when;
    let schedule = base.details.when != *when || base.rule != event.rule;
    let (start, rule) = match &event.rule {
        Some(rule) => series(when, rule).map(|(start, rule)| (start, Some(rule)))?,
        None => (when.clone(), None),
    };
    // The dates that differ, by their original start, as they stand in the text.
    let reader = Reader { calendar, owner };
    let mut known: BTreeMap<String, Component> = BTreeMap::new();
    for date in calendar.parts("VEVENT").filter(|date| date.get("RECURRENCE-ID").is_some()) {
        known.insert(base.details.when.key(reader.original(date, &base.details.when)?), date.copy());
    }
    let cancelled = |event: &Event| -> BTreeSet<String> { event.exceptions.iter().filter(|e| e.details.is_none()).map(|e| e.original.clone()).collect() };

    let master = calendar.dates_mut().find(|date| date.get("RECURRENCE-ID").is_none()).ok_or(Error::InvalidTime)?;
    let before = master.copy();
    write_details(master, Some(&base.details), &event.details, schedule.then_some(&start), owner)?;
    if schedule {
        match &rule {
            Some(rule) => master.set("RRULE", "", rule),
            None => master.remove("RRULE"),
        }
    }
    let gone = cancelled(event);
    if schedule || gone != cancelled(base) {
        master.remove("EXDATE");
        for original in &gone {
            let (params, value) = moment(when.parse_key(original)?, when);
            master.add("EXDATE", &params, &value);
        }
    }
    match event.call {
        Some(call) => master.set(CALL, "", call.name()),
        None => master.remove(CALL),
    }
    let replanned = schedule || gone != cancelled(base) || event.call != base.call;
    if replanned || differs(&base.details, &event.details) {
        master.touch(now, replanned || revises(&base.details, &event.details));
    }

    let mut dates = vec![];
    for exception in &event.exceptions {
        let old = base.exceptions.iter().find(|old| old.original == exception.original);
        let found = known.remove(&exception.original);
        let Some(details) = &exception.details else {
            // One that was cancelled in this way stays as it is, unless it is listed now.
            dates.extend(found.filter(|_| !schedule && gone == cancelled(base)));
            continue;
        };
        if found.is_none() && only_local(event, exception) {
            continue;
        }
        let (mut date, was) = match (found, old.and_then(|old| old.details.as_ref())) {
            (Some(date), Some(was)) => (date, Some(was)),
            _ => (single_date(&before), None),
        };
        if was.is_some_and(|was| !differs(was, details)) && !schedule {
            dates.push(date);
            continue;
        }
        let moved = was.is_none_or(|was| was.when != details.when);
        write_details(&mut date, was.or(Some(&base.details)), details, moved.then_some(&details.when), owner)?;
        let (params, value) = moment(when.parse_key(&exception.original)?, when);
        date.set("RECURRENCE-ID", &params, &value);
        let before = was.cloned().or_else(|| regular(base, &exception.original));
        date.touch(now, schedule || before.is_none_or(|before| revises(&before, details)));
        dates.push(date);
    }
    calendar.items.retain(|item| !matches!(item, Item::Component(c) if c.name == "VEVENT" && c.get("RECURRENCE-ID").is_some()));
    calendar.items.extend(dates.into_iter().map(Item::Component));
    Ok(true)
}

/// Whether guests have to know about the change.
fn revises(a: &Details, b: &Details) -> bool {
    let people = |details: &Details| -> BTreeMap<String, bool> { details.guests.iter().map(|guest| (guest.email.expose().to_owned(), guest.optional)).collect() };
    a.when != b.when || a.title != b.title || a.location != b.location || a.notes != b.notes || people(a) != people(b)
}

fn differs(a: &Details, b: &Details) -> bool {
    let plain = |details: &Details| Details { color: None, ..details.clone() };
    plain(a) != plain(b)
}

/// `when` is set where the time has to be written.
fn write_details(date: &mut Component, was: Option<&Details>, is: &Details, when: Option<&When>, owner: &Owner) -> Result<(), Error> {
    let changed = |same: fn(&Details, &Details) -> bool| was.is_none_or(|was| !same(was, is));
    if let Some(when) = when {
        let (params, value) = moment(when.start(), when);
        date.set("DTSTART", &params, &value);
        date.remove("DURATION");
        if when.length() > TimeDelta::zero() {
            let (params, value) = moment(when.start() + when.length(), when);
            date.set("DTEND", &params, &value);
        } else {
            date.remove("DTEND");
        }
    }
    if changed(|a, b| a.title == b.title) {
        date.set("SUMMARY", "", &escape(is.title.expose()));
    }
    if changed(|a, b| a.location == b.location) {
        date.set_text("LOCATION", is.location.expose());
        // Apple shows this place instead of the text.
        date.remove("X-APPLE-STRUCTURED-LOCATION");
    }
    if changed(|a, b| a.notes == b.notes) {
        date.set_text("DESCRIPTION", is.notes.expose());
    }
    if changed(|a, b| a.free == b.free) {
        date.set("TRANSP", "", if is.free { "TRANSPARENT" } else { "OPAQUE" });
    }
    if changed(|a, b| a.private == b.private) {
        if is.private { date.set("CLASS", "", "PRIVATE") } else { date.remove("CLASS") }
    }
    if changed(|a, b| a.guests == b.guests) {
        write_guests(date, &is.guests, owner)?;
    }
    let wanted: BTreeSet<i32> = is.reminders.iter().copied().collect();
    let present: BTreeSet<i32> = date.parts("VALARM").filter_map(minutes).collect();
    if was.is_none_or(|was| was.reminders.iter().copied().collect::<BTreeSet<_>>() != wanted) || present != wanted {
        date.items.retain(|item| !matches!(item, Item::Component(c) if c.name == "VALARM" && minutes(c).is_some_and(|m| !wanted.contains(&m))));
        for minutes in wanted.difference(&present) {
            let mut alarm = Component { name: "VALARM".into(), items: vec![] };
            alarm.add("ACTION", "", "DISPLAY");
            alarm.add("DESCRIPTION", "", &escape(is.title.expose()));
            alarm.add("TRIGGER", "", &trigger(*minutes));
            date.items.push(Item::Component(alarm));
        }
    }
    Ok(())
}

/// What the app does not know about a guest stays.
fn write_guests(date: &mut Component, guests: &[Guest], owner: &Owner) -> Result<(), Error> {
    let own = |guest: &Guest| owner.addresses.iter().any(|own| own == guest.email.expose());
    if guests.iter().all(own) {
        date.remove("ATTENDEE");
        date.remove("ORGANIZER");
        return Ok(());
    }
    let find = |p: &Property| guests.iter().find(|guest| p.mail().as_deref() == Some(guest.email.expose()));
    date.items.retain(|item| !matches!(item, Item::Property(p) if p.name == "ATTENDEE" && !p.is_of(owner) && find(p).is_none()));
    let mut known = BTreeSet::new();
    for item in &mut date.items {
        let Item::Property(p) = item else { continue };
        let Some(guest) = Some(&*p).filter(|p| p.name == "ATTENDEE").and_then(find) else { continue };
        known.insert(guest.email.expose());
        if p.is_optional() != guest.optional {
            p.set_param("ROLE", Some(role(guest.optional)));
        }
        if p.answer() != guest.answer {
            p.set_param("PARTSTAT", Some(partstat(guest.answer)));
            p.set_param("RSVP", (guest.answer == Answer::Open).then_some("TRUE"));
        }
    }
    let mut lines = vec![];
    // A file from elsewhere can name someone else. Invitations go out in the user's name.
    if date.get("ORGANIZER").is_none_or(|organizer| !organizer.is_of(owner)) {
        date.remove("ORGANIZER");
        date.items.retain(|item| !matches!(item, Item::Property(p) if p.name == "ATTENDEE" && p.is_of(owner)));
        lines.extend(host(owner)?);
    }
    lines.extend(guests.iter().filter(|guest| !known.contains(guest.email.expose()) && !own(guest)).map(attendee));
    for (name, params, value) in lines {
        date.add(name, &params, &value);
    }
    Ok(())
}

/// Describes the zones that the event uses and the file does not know yet.
fn add_zones(calendar: &mut Component, event: &Event, now: DateTime<Utc>) {
    let (mut zones, mut text) = (Zones::default(), Lines::default());
    zones.collect(event);
    text.add("BEGIN", "VCALENDAR");
    zones.write(&mut text, now);
    text.add("END", "VCALENDAR");
    let used: BTreeSet<String> = calendar.parts("VEVENT").flat_map(|date| ["DTSTART", "DTEND", "RECURRENCE-ID", "EXDATE"].into_iter().flat_map(|name| date.all(name))).filter_map(|p| p.param("TZID").map(str::to_owned)).collect();
    let known: BTreeSet<String> = calendar.parts("VTIMEZONE").filter_map(|zone| zone.value("TZID").map(str::to_owned)).collect();
    for item in parse(&text.0).into_iter().flat_map(|found| found.items) {
        let Item::Component(zone) = item else { continue };
        let name = zone.value("TZID").unwrap_or_default();
        if used.contains(name) && !known.contains(name) && !is_utc(name) {
            let at = calendar.items.iter().position(|item| matches!(item, Item::Component(_))).unwrap_or(calendar.items.len());
            calendar.items.insert(at, Item::Component(zone));
        }
    }
}

/// The zone that a Microsoft program or the time zone database calls so.
pub fn zone_named(name: &str) -> Option<Tz> {
    let known = WINDOWS.iter().find(|(windows, _)| windows.eq_ignore_ascii_case(name)).map_or(name, |(_, zone)| zone);
    known.parse().ok()
}
/// What Microsoft programs call a zone. They have one name for all zones with the same clock.
pub fn windows_name(zone: Tz) -> Option<&'static str> {
    let same = |other: &str| {
        let Ok(other) = other.parse::<Tz>() else { return false };
        let start = NaiveDate::from_ymd_opt(YEAR, 1, 1).unwrap_or_default().and_time(NaiveTime::MIN);
        let offset = |zone: Tz, week: i64| zone.offset_from_utc_datetime(&(start + chrono::TimeDelta::weeks(week))).fix();
        (0..104).all(|week| offset(zone, week) == offset(other, week))
    };
    let exact = WINDOWS.iter().find(|(_, known)| *known == zone.name());
    exact.or_else(|| WINDOWS.iter().find(|(_, known)| same(known))).map(|(windows, _)| *windows)
}

/// Names that Microsoft programs use, and the zones to try for one that is only described.
const WINDOWS: &[(&str, &str)] = &[
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("Romance Standard Time", "Europe/Paris"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("FLE Standard Time", "Europe/Helsinki"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("W. Central Africa Standard Time", "Africa/Lagos"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("Iran Standard Time", "Asia/Tehran"),
    ("Pakistan Standard Time", "Asia/Karachi"),
    ("India Standard Time", "Asia/Kolkata"),
    ("Bangladesh Standard Time", "Asia/Dhaka"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("Taipei Standard Time", "Asia/Taipei"),
    ("W. Australia Standard Time", "Australia/Perth"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("AUS Central Standard Time", "Australia/Darwin"),
    ("Cen. Australia Standard Time", "Australia/Adelaide"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("E. Australia Standard Time", "Australia/Brisbane"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("Eastern Standard Time", "America/New_York"),
    ("US Eastern Standard Time", "America/Indiana/Indianapolis"),
    ("Central Standard Time", "America/Chicago"),
    ("Central Standard Time (Mexico)", "America/Mexico_City"),
    ("Mountain Standard Time", "America/Denver"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Newfoundland Standard Time", "America/St_Johns"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Argentina/Buenos_Aires"),
    ("SA Pacific Standard Time", "America/Bogota"),
    ("Pacific SA Standard Time", "America/Santiago"),
    ("UTC", "UTC"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("Morocco Standard Time", "Africa/Casablanca"),
    ("South Sudan Standard Time", "Africa/Juba"),
    ("Sudan Standard Time", "Africa/Khartoum"),
    ("E. Africa Standard Time", "Africa/Nairobi"),
    ("Sao Tome Standard Time", "Africa/Sao_Tome"),
    ("Libya Standard Time", "Africa/Tripoli"),
    ("Namibia Standard Time", "Africa/Windhoek"),
    ("Aleutian Standard Time", "America/Adak"),
    ("Tocantins Standard Time", "America/Araguaina"),
    ("Paraguay Standard Time", "America/Asuncion"),
    ("Bahia Standard Time", "America/Bahia"),
    ("Eastern Standard Time (Mexico)", "America/Cancun"),
    ("Venezuela Standard Time", "America/Caracas"),
    ("SA Eastern Standard Time", "America/Cayenne"),
    ("Central Brazilian Standard Time", "America/Cuiaba"),
    ("Greenland Standard Time", "America/Godthab"),
    ("Turks And Caicos Standard Time", "America/Grand_Turk"),
    ("Central America Standard Time", "America/Guatemala"),
    ("Cuba Standard Time", "America/Havana"),
    ("SA Western Standard Time", "America/La_Paz"),
    ("Mountain Standard Time (Mexico)", "America/Mazatlan"),
    ("Saint Pierre Standard Time", "America/Miquelon"),
    ("Montevideo Standard Time", "America/Montevideo"),
    ("Haiti Standard Time", "America/Port-au-Prince"),
    ("Magallanes Standard Time", "America/Punta_Arenas"),
    ("Canada Central Standard Time", "America/Regina"),
    ("Pacific Standard Time (Mexico)", "America/Tijuana"),
    ("Yukon Standard Time", "America/Whitehorse"),
    ("Jordan Standard Time", "Asia/Amman"),
    ("Arabic Standard Time", "Asia/Baghdad"),
    ("Azerbaijan Standard Time", "Asia/Baku"),
    ("Altai Standard Time", "Asia/Barnaul"),
    ("Middle East Standard Time", "Asia/Beirut"),
    ("Central Asia Standard Time", "Asia/Bishkek"),
    ("Transbaikal Standard Time", "Asia/Chita"),
    ("Sri Lanka Standard Time", "Asia/Colombo"),
    ("Syria Standard Time", "Asia/Damascus"),
    ("West Bank Standard Time", "Asia/Hebron"),
    ("W. Mongolia Standard Time", "Asia/Hovd"),
    ("North Asia East Standard Time", "Asia/Irkutsk"),
    ("Afghanistan Standard Time", "Asia/Kabul"),
    ("Russia Time Zone 11", "Asia/Kamchatka"),
    ("Nepal Standard Time", "Asia/Katmandu"),
    ("North Asia Standard Time", "Asia/Krasnoyarsk"),
    ("Magadan Standard Time", "Asia/Magadan"),
    ("N. Central Asia Standard Time", "Asia/Novosibirsk"),
    ("Omsk Standard Time", "Asia/Omsk"),
    ("North Korea Standard Time", "Asia/Pyongyang"),
    ("Qyzylorda Standard Time", "Asia/Qyzylorda"),
    ("Myanmar Standard Time", "Asia/Rangoon"),
    ("Sakhalin Standard Time", "Asia/Sakhalin"),
    ("Russia Time Zone 10", "Asia/Srednekolymsk"),
    ("West Asia Standard Time", "Asia/Tashkent"),
    ("Georgian Standard Time", "Asia/Tbilisi"),
    ("Tomsk Standard Time", "Asia/Tomsk"),
    ("Ulaanbaatar Standard Time", "Asia/Ulaanbaatar"),
    ("Vladivostok Standard Time", "Asia/Vladivostok"),
    ("Yakutsk Standard Time", "Asia/Yakutsk"),
    ("Ekaterinburg Standard Time", "Asia/Yekaterinburg"),
    ("Caucasus Standard Time", "Asia/Yerevan"),
    ("Azores Standard Time", "Atlantic/Azores"),
    ("Cape Verde Standard Time", "Atlantic/Cape_Verde"),
    ("Aus Central W. Standard Time", "Australia/Eucla"),
    ("Tasmania Standard Time", "Australia/Hobart"),
    ("Lord Howe Standard Time", "Australia/Lord_Howe"),
    ("UTC-11", "Etc/GMT+11"),
    ("Dateline Standard Time", "Etc/GMT+12"),
    ("UTC-02", "Etc/GMT+2"),
    ("UTC-08", "Etc/GMT+8"),
    ("UTC-09", "Etc/GMT+9"),
    ("UTC+12", "Etc/GMT-12"),
    ("UTC+13", "Etc/GMT-13"),
    ("Astrakhan Standard Time", "Europe/Astrakhan"),
    ("Kaliningrad Standard Time", "Europe/Kaliningrad"),
    ("Belarus Standard Time", "Europe/Minsk"),
    ("Russia Time Zone 3", "Europe/Samara"),
    ("Saratov Standard Time", "Europe/Saratov"),
    ("Volgograd Standard Time", "Europe/Volgograd"),
    ("Mauritius Standard Time", "Indian/Mauritius"),
    ("Samoa Standard Time", "Pacific/Apia"),
    ("Bougainville Standard Time", "Pacific/Bougainville"),
    ("Chatham Islands Standard Time", "Pacific/Chatham"),
    ("Easter Island Standard Time", "Pacific/Easter"),
    ("Fiji Standard Time", "Pacific/Fiji"),
    ("Central Pacific Standard Time", "Pacific/Guadalcanal"),
    ("Line Islands Standard Time", "Pacific/Kiritimati"),
    ("Marquesas Standard Time", "Pacific/Marquesas"),
    ("Norfolk Standard Time", "Pacific/Norfolk"),
    ("West Pacific Standard Time", "Pacific/Port_Moresby"),
    ("Tonga Standard Time", "Pacific/Tongatapu"),
];
