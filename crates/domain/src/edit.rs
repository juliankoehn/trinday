use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::event::{Details, Error, Event, Exception, validate};
use crate::recur::{Series, Until};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    This,
    Following,
    All,
}

/// What the event, or the chosen date of a series, looks like after the edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    #[serde(flatten)]
    pub details: Details,
    pub rule: Option<String>,
    pub calendar_id: Uuid,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub upsert: Vec<Event>,
    pub delete: Vec<Uuid>,
}

impl Changes {
    fn write(upsert: Vec<Event>) -> Result<Self, Error> {
        upsert.iter().try_for_each(validate)?;
        Ok(Self { upsert, delete: vec![] })
    }
}

pub fn create(edit: Edit, id: Uuid) -> Result<Changes, Error> {
    let event = Event { id, calendar_id: edit.calendar_id, details: edit.details, rule: edit.rule, exceptions: vec![], version: 0 };
    Changes::write(vec![from_first_date(event)?])
}

/// `original` names the date the user edited; without it a series is edited from its first date.
pub fn change(event: &Event, original: Option<&str>, scope: Scope, mut edit: Edit, new_id: Uuid) -> Result<Changes, Error> {
    edit.details.when = edit.details.when.in_zone_of(&event.details.when)?;
    let Some(rule) = &event.rule else {
        let next = Event { calendar_id: edit.calendar_id, details: edit.details, rule: edit.rule, ..event.clone() };
        return Changes::write(vec![from_first_date(next)?]);
    };
    let when = &event.details.when;
    let date = original.map_or(Ok(when.start()), |key| when.parse_key(key))?;
    let (index, before) = Series::new(when, rule)?.find(date)?;

    match scope {
        Scope::This if edit.calendar_id == event.calendar_id => {
            Changes::write(vec![with_exception(event, date, Some(edit.details))])
        }
        // A series lives in one calendar, so a date moved to another one becomes its own event.
        Scope::This => {
            let single = Event {
                id: new_id,
                calendar_id: edit.calendar_id,
                details: edit.details,
                rule: None,
                exceptions: vec![],
                version: 0,
            };
            Changes::write(vec![with_exception(event, date, None), single])
        }
        Scope::Following if index > 0 => {
            let mut tail = event.clone();
            (tail.id, tail.version) = (new_id, 0);
            tail.details.when = when.starting(date);
            tail.rule = Some(shorten(rule, index));
            tail.exceptions.retain(|e| when.parse_key(&e.original).is_ok_and(|start| start >= date));
            if edit.rule.as_ref() == Some(rule) {
                edit.rule = tail.rule.clone();
            }
            Changes::write(vec![head(event, rule, date, index, before)?, change_all(&tail, date, edit)?])
        }
        Scope::Following | Scope::All => Changes::write(vec![change_all(event, date, edit)?]),
    }
}

pub fn remove(event: &Event, original: Option<&str>, scope: Scope) -> Result<Changes, Error> {
    let gone = Changes { upsert: vec![], delete: vec![event.id] };
    let (Some(rule), Some(key)) = (&event.rule, original) else { return Ok(gone) };
    let when = &event.details.when;
    let date = when.parse_key(key)?;
    let series = Series::new(when, rule)?;
    let (index, before) = series.find(date)?;

    match scope {
        Scope::This => {
            let next = with_exception(event, date, None);
            let cancelled = |start| {
                let key = when.key(start);
                next.exceptions.iter().any(|e| e.original == key && e.details.is_none())
            };
            if series.starts().all(cancelled) { Ok(gone) } else { Changes::write(vec![next]) }
        }
        Scope::Following if index > 0 => Changes::write(vec![head(event, rule, date, index, before)?]),
        Scope::Following | Scope::All => Ok(gone),
    }
}

fn with_exception(event: &Event, date: NaiveDateTime, details: Option<Details>) -> Event {
    let mut next = event.clone();
    let original = event.details.when.key(date);
    next.exceptions.retain(|e| e.original != original);
    next.exceptions.push(Exception { original, details });
    next.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
    next
}

/// The part of a series before `date`.
fn head(event: &Event, rule: &str, date: NaiveDateTime, index: u32, before: Option<NaiveDateTime>) -> Result<Event, Error> {
    let when = &event.details.when;
    let mut head = event.clone();
    head.exceptions.retain(|e| when.parse_key(&e.original).is_ok_and(|start| start < date));
    head.rule = Some(match (part(rule, "COUNT"), before) {
        (None, Some(before)) => with_part(rule, "UNTIL", &Until::Time(before).write(when)?),
        _ => with_part(rule, "COUNT", &index.to_string()),
    });
    Ok(head)
}

/// Makes every date look like the edited one. Texts the user did not touch stay as they are on changed dates.
fn change_all(event: &Event, date: NaiveDateTime, edit: Edit) -> Result<Event, Error> {
    let when = &event.details.when;
    let key = when.key(date);
    let changed = event.exceptions.iter().find(|e| e.original == key).and_then(|e| e.details.as_ref());
    let shown = changed.cloned().unwrap_or_else(|| Details { when: when.starting(date), ..event.details.clone() });

    let mut next = event.clone();
    next.calendar_id = edit.calendar_id;
    let update = |details: &mut Details| {
        for (old, new, target) in [
            (&shown.title, &edit.details.title, &mut details.title),
            (&shown.location, &edit.details.location, &mut details.location),
            (&shown.notes, &edit.details.notes, &mut details.notes),
        ] {
            if old != new {
                *target = new.clone();
            }
        }
    };
    update(&mut next.details);
    next.exceptions.iter_mut().filter_map(|e| e.details.as_mut()).for_each(update);

    let Some(rule) = edit.rule else {
        return Ok(Event { details: edit.details, rule: None, exceptions: vec![], ..next });
    };
    let same_rule = event.rule.as_deref() == Some(&rule);
    let mut rule = rule;
    if edit.details.when != shown.when {
        let target = edit.details.when.start();
        let by_day = ["BYDAY", "BYMONTHDAY", "BYMONTH", "BYYEARDAY", "BYWEEKNO"].iter().any(|name| part(&rule, name).is_some());
        let shift = |time: NaiveDateTime| {
            if by_day { time.date().and_time(target.time()) } else { time + (target - date) }
        };
        next.exceptions.retain(|e| e.original != key || e.details.is_none());
        for exception in &mut next.exceptions {
            exception.original = edit.details.when.key(shift(when.parse_key(&exception.original)?));
        }
        next.details.when = edit.details.when.starting(shift(when.start()));
        if let Some(until) = part(&rule, "UNTIL").filter(|_| same_rule) {
            let until = Until::parse(until, when)?.map(shift).write(&next.details.when)?;
            rule = with_part(&rule, "UNTIL", &until);
        }
    }
    next.rule = Some(rule);
    if same_rule { Ok(next) } else { from_first_date(next) }
}

/// Lets a series start on the first date its rule names and drops exceptions the rule no longer has.
fn from_first_date(mut event: Event) -> Result<Event, Error> {
    let Some(rule) = &event.rule else { return Ok(event) };
    let series = Series::new(&event.details.when, rule)?;
    let first = series.starts().next().ok_or(Error::InvalidRule)?;
    let when = event.details.when.starting(first);
    event.exceptions.retain(|e| when.parse_key(&e.original).is_ok_and(|start| series.find(start).is_ok()));
    event.details.when = when;
    Ok(event)
}

fn shorten(rule: &str, by: u32) -> String {
    match part(rule, "COUNT").and_then(|count| count.parse::<u32>().ok()) {
        Some(count) => with_part(rule, "COUNT", &count.saturating_sub(by).to_string()),
        None => rule.to_owned(),
    }
}

fn part<'a>(rule: &'a str, name: &str) -> Option<&'a str> {
    rule.split(';').find_map(|part| part.strip_prefix(name)?.strip_prefix('='))
}

fn with_part(rule: &str, name: &str, value: &str) -> String {
    let kept = rule.split(';').filter(|p| p.split('=').next() != Some(name));
    kept.map(str::to_owned).chain([format!("{name}={value}")]).collect::<Vec<_>>().join(";")
}
