use std::collections::BTreeSet;

use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, TimeDelta};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::event::{Details, Error, Event, Exception, Task, When, validate};
use crate::guests::{ask_again, carry_over, reopen};
use crate::meeting::Call;
use crate::recur::{Series, Until, span, to_local, to_utc};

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
    #[serde(default)]
    pub task: Option<Task>,
    #[serde(default)]
    pub call: Option<Call>,
    /// The user chose the zone of `when`. Otherwise it is only the one they look from, and the event keeps its own.
    #[serde(default)]
    pub own_zone: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub upsert: Vec<Event>,
    pub delete: Vec<Uuid>,
}

impl Changes {
    fn write(mut upsert: Vec<Event>) -> Result<Self, Error> {
        for event in upsert.iter_mut().filter(|event| !event.details.location.expose().is_empty()) {
            event.call = None;
        }
        upsert.iter().try_for_each(validate)?;
        Ok(Self { upsert, delete: vec![] })
    }
}

pub fn create(edit: Edit, id: Uuid) -> Result<Changes, Error> {
    let mut event = Event { id, calendar_id: edit.calendar_id, details: edit.details, rule: edit.rule, exceptions: vec![], task: edit.task, locked: None, organizer: None, call: edit.call, version: 0 };
    event.details.answer = None;
    ask_again(&mut event);
    Changes::write(vec![from_first_date(event)?])
}

/// `original` names the date the user edited; without it a series is edited from its first date.
pub fn change(event: &Event, original: Option<&str>, scope: Scope, mut edit: Edit, new_id: Uuid) -> Result<Changes, Error> {
    let view = edit.details.when.clone();
    if event.rule.is_some() || !edit.own_zone {
        edit.details.when = edit.details.when.in_zone_of(&event.details.when)?;
    }
    let Some(rule) = &event.rule else {
        let mut next = Event { calendar_id: edit.calendar_id, details: edit.details, rule: edit.rule, task: edit.task, call: edit.call, ..event.clone() };
        if next.details.when != event.details.when || next.rule.is_some() {
            ask_again(&mut next);
        }
        return Changes::write(vec![from_first_date(next)?]);
    };
    let when = &event.details.when;
    let date = original.map_or(Ok(when.start()), |key| when.parse_key(key))?;
    let (index, before) = Series::new(when, rule)?.find(date)?;
    let roll = roll(when, date, &view, &edit.details.when)?;

    match scope {
        Scope::This if edit.calendar_id == event.calendar_id => {
            let key = when.key(date);
            let known = event.exceptions.iter().find(|e| e.original == key).and_then(|e| e.details.as_ref());
            if known.map_or_else(|| when.starting(date), |known| known.when.clone()) != edit.details.when {
                reopen(&mut edit.details.guests);
            }
            Changes::write(vec![with_exception(event, date, Some(edit.details))])
        }
        // A series lives in one calendar, so a date moved to another one becomes its own event.
        Scope::This => {
            reopen(&mut edit.details.guests);
            let single = Event {
                id: new_id,
                calendar_id: edit.calendar_id,
                details: edit.details,
                rule: None,
                exceptions: vec![],
                task: None,
                locked: None,
                organizer: None,
                call: edit.call,
                version: 0,
            };
            Changes::write(vec![with_exception(event, date, None), single])
        }
        Scope::Following if index > 0 => {
            let fixed = edit.rule.as_ref() == Some(rule) && part(rule, "FREQ") == Some("WEEKLY") && part(rule, "BYDAY").is_some();
            let mut tail = event.clone();
            (tail.id, tail.version) = (new_id, 0);
            tail.details.when = when.starting(date);
            tail.rule = Some(shorten(rule, index));
            tail.exceptions.retain(|e| when.parse_key(&e.original).is_ok_and(|start| start >= date));
            if edit.rule.as_ref() == Some(rule) {
                edit.rule = tail.rule.clone();
            }
            let mut tail = change_all(&tail, date, edit, roll)?;
            ask_again(&mut tail);
            let mut head = head(event, rule, date, index, before)?;
            if fixed {
                // Dropped onto an earlier date of the series: that one belongs to the new part now.
                let earlier: Vec<_> = Series::new(when, rule)?.starts().take_while(|start| *start < date).collect();
                let last = earlier.last().map(NaiveDateTime::date);
                let taken: BTreeSet<_> = dates(&tail)?.map(|start| start.date()).take_while(|day| Some(*day) <= last).collect();
                for start in earlier.iter().filter(|start| taken.contains(&start.date())) {
                    head = with_exception(&head, *start, None);
                }
                if earlier.iter().all(|start| is_cancelled(&head, *start)) {
                    return Changes::write(vec![Event { id: event.id, version: event.version, ..tail }]);
                }
            }
            Changes::write(vec![head, tail])
        }
        Scope::Following | Scope::All => {
            let mut next = change_all(event, date, edit, roll)?;
            if next.details.when != event.details.when || next.rule != event.rule {
                ask_again(&mut next);
            }
            Changes::write(vec![next])
        }
    }
}

/// What the event, or the chosen date of a series, looks like now. Fails when that date was cancelled.
/// Without a date it is the first one of a series, which `change` compares with.
pub fn date_of(event: &Event, original: Option<&str>) -> Result<Details, Error> {
    let Some(rule) = &event.rule else { return Ok(event.details.clone()) };
    let when = &event.details.when;
    let date = original.map_or(Ok(when.start()), |key| when.parse_key(key))?;
    let key = when.key(date);
    if let Some(known) = event.exceptions.iter().find(|exception| exception.original == key) {
        return match (&known.details, original) {
            (Some(details), _) => Ok(details.clone()),
            (None, None) => Ok(event.details.clone()),
            (None, Some(_)) => Err(Error::UnknownOccurrence),
        };
    }
    Series::new(when, rule)?.find(date)?;
    Ok(Details { when: when.starting(date), ..event.details.clone() })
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
            if series.starts().all(|start| is_cancelled(&next, start)) { Ok(gone) } else { Changes::write(vec![next]) }
        }
        Scope::Following if index > 0 => Changes::write(vec![head(event, rule, date, index, before)?]),
        Scope::Following | Scope::All => Ok(gone),
    }
}

/// How many days the dates of the event move on its own clock when they stay on the same day where the user looks from.
/// Eight in the evening in New York and eight in the morning are the same day in Berlin.
fn roll(when: &When, date: NaiveDateTime, view: &When, target: &When) -> Result<i64, Error> {
    let (Some(own), Some(viewed)) = (when.zone()?, view.zone()?) else { return Ok(0) };
    let shown = to_local(to_utc(date, own), viewed).date();
    Ok(((shown - date.date()) - (view.start().date() - target.start().date())).num_days())
}

fn is_cancelled(event: &Event, start: NaiveDateTime) -> bool {
    let key = event.details.when.key(start);
    event.exceptions.iter().any(|e| e.original == key && e.details.is_none())
}
/// The dates of a series that were not cancelled.
fn dates(event: &Event) -> Result<impl Iterator<Item = NaiveDateTime>, Error> {
    let series = Series::new(&event.details.when, event.rule.as_deref().ok_or(Error::InvalidRule)?)?;
    let stop = event.exceptions.len();
    let starts: Vec<_> = series.starts().take(DATES + stop).filter(|start| !is_cancelled(event, *start)).collect();
    Ok(starts.into_iter())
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

fn replace<T: Clone + PartialEq>(old: &T, new: &T, target: &mut T) {
    if old != new {
        target.clone_from(new);
    }
}

/// Makes every date look like the edited one. Texts the user did not touch stay as they are on changed dates.
fn change_all(event: &Event, date: NaiveDateTime, mut edit: Edit, roll: i64) -> Result<Event, Error> {
    let when = &event.details.when;
    let key = when.key(date);
    let changed = event.exceptions.iter().find(|e| e.original == key).and_then(|e| e.details.as_ref());
    let shown = changed.cloned().unwrap_or_else(|| Details { when: when.starting(date), ..event.details.clone() });

    // A date inside the spring gap is shown an hour later; that alone is no change of time.
    let shown_span = span(&shown.when)?;
    if shown_span.is_some() && shown_span == span(&edit.details.when)? {
        edit.details.when = shown.when.clone();
    }

    let mut next = event.clone();
    next.calendar_id = edit.calendar_id;
    next.call = edit.call;
    let update = |details: &mut Details| {
        let new = &edit.details;
        replace(&shown.title, &new.title, &mut details.title);
        replace(&shown.location, &new.location, &mut details.location);
        replace(&shown.notes, &new.notes, &mut details.notes);
        replace(&shown.reminders, &new.reminders, &mut details.reminders);
        replace(&shown.color, &new.color, &mut details.color);
        replace(&shown.free, &new.free, &mut details.free);
        replace(&shown.private, &new.private, &mut details.private);
        carry_over(&shown.guests, &new.guests, &mut details.guests);
    };
    update(&mut next.details);
    next.exceptions.iter_mut().filter_map(|e| e.details.as_mut()).for_each(update);

    let Some(rule) = edit.rule else {
        return Ok(Event { details: edit.details, rule: None, exceptions: vec![], ..next });
    };
    let same_rule = event.rule.as_deref() == Some(&rule);
    let mut rule = rule;
    let mut by_month = false;
    if edit.details.when != shown.when {
        let target = edit.details.when.start();
        if same_rule && let Some(pattern) = Pattern::moved(&rule, date.date(), target.date(), roll) {
            return pattern.apply(event, next, &key, &edit.details.when);
        }
        rule = without_implied(&rule, date.date());
        let by_day = ["BYDAY", "BYMONTHDAY", "BYMONTH", "BYYEARDAY", "BYWEEKNO"].iter().any(|name| part(&rule, name).is_some());
        // Which day such a rule should name now cannot be told, and moving only the time would be wrong.
        if same_rule && by_day && target.date() != date.date() {
            return Err(Error::FixedDays);
        }
        by_month = !by_day && matches!(part(&rule, "FREQ"), Some("MONTHLY" | "YEARLY"));
        let shift = |time: NaiveDateTime| {
            if by_day { time.date().and_time(target.time()) } else { time + (target - date) }
        };
        // Months differ in length, so such a series moves to the new day of the month and skips months without it.
        let months = months_of(target) - months_of(date);
        let moved = |time: NaiveDateTime, later: i32| {
            if !by_month {
                return Some(shift(time));
            }
            let index = months_of(time) + months + later;
            let day = NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, target.day())?;
            Some(day.and_time(target.time()))
        };
        let step = part(&rule, "INTERVAL").and_then(|n| n.parse::<i32>().ok()).unwrap_or(1)
            * if part(&rule, "FREQ") == Some("YEARLY") { 12 } else { 1 };
        let first = (0..100).find_map(|n| moved(when.start(), n * step)).ok_or(Error::InvalidRule)?;

        next.exceptions.retain(|e| e.original != key || e.details.is_none());
        let mut kept = Vec::new();
        for mut exception in std::mem::take(&mut next.exceptions) {
            if let Some(start) = moved(when.parse_key(&exception.original)?, 0) {
                exception.original = edit.details.when.key(start);
                kept.push(exception);
            }
        }
        next.exceptions = kept;
        next.details.when = edit.details.when.starting(first);
        let days = if by_day { TimeDelta::zero() } else { target.date() - date.date() };
        if let Some(until) = part(&rule, "UNTIL").filter(|_| same_rule) {
            let until = Until::parse(until, when)?.map(days, shift).write(&next.details.when)?;
            rule = with_part(&rule, "UNTIL", &until);
        }
    }
    if !same_rule && let Some(first) = first_with(&rule, next.details.when.start(), edit.details.when.start()) {
        next.details.when = next.details.when.starting(first);
    }
    next.rule = Some(rule);
    if same_rule && !by_month { Ok(next) } else { from_first_date(next) }
}

/// Enough dates of a weekly series to cover the first two weeks it takes place in.
const DATES: usize = 14;
const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// Drops a day of the month or year that says no more than the date itself, so the rule can follow the date.
fn without_implied(rule: &str, date: NaiveDate) -> String {
    let yearly = part(rule, "FREQ") == Some("YEARLY");
    let is = |name: &str, value: u32| part(rule, name) == Some(&value.to_string());
    let implied = match part(rule, "FREQ") {
        Some("MONTHLY") => is("BYMONTHDAY", date.day()),
        Some("YEARLY") => is("BYMONTH", date.month()) && (part(rule, "BYMONTHDAY").is_none() || is("BYMONTHDAY", date.day())),
        _ => false,
    };
    let kept: Vec<_> = rule.split(';').filter(|p| !(p.starts_with("BYMONTHDAY=") || yearly && p.starts_with("BYMONTH="))).collect();
    if implied && kept.iter().all(|p| is_plain(p) && !p.starts_with("BYDAY=")) { kept.join(";") } else { rule.to_owned() }
}

/// Whether a part belongs to the rules whose dates can be worked out here.
fn is_plain(part: &str) -> bool {
    ["FREQ", "INTERVAL", "BYDAY", "COUNT", "UNTIL", "WKST"].contains(&part.split('=').next().unwrap_or_default())
}
fn weekday_index(name: &str) -> Option<i64> {
    WEEKDAYS.iter().position(|day| *day == name).map(|i| i as i64)
}
fn weekday(day: NaiveDate) -> i64 {
    day.weekday().num_days_from_monday().into()
}
/// The weekday of a month with its number, or the last one.
fn nth_weekday(month: NaiveDate, n: i64, day: i64) -> Option<NaiveDate> {
    let first = month.with_day(1)?;
    if n < 0 {
        let last = first + Months::new(1) - Days::new(1);
        return Some(last - TimeDelta::days((weekday(last) - day).rem_euclid(7)));
    }
    Some(first + TimeDelta::days((day - weekday(first)).rem_euclid(7) + (n - 1) * 7))
}

/// A series on fixed weekdays after one of its dates was dragged to another day.
enum Pattern {
    /// Weekday `from` becomes `to`, and everything moves by whole weeks.
    /// Before that, every date moves by `roll` days. With `merges` the series had `to` already, so both become one date.
    Weekly { by_day: String, from: i64, to: i64, weeks: i64, week_start: i64, merges: bool, roll: i64 },
    Monthly { by_day: String, n: i64, to: i64, months: i32 },
}

impl Pattern {
    fn moved(rule: &str, date: NaiveDate, target: NaiveDate, roll: i64) -> Option<Self> {
        if !rule.split(';').all(is_plain) {
            return None;
        }
        let by_day = part(rule, "BYDAY")?;
        let to = weekday(target);
        match part(rule, "FREQ")? {
            "WEEKLY" => {
                let rolled = |day: i64| (day + roll).rem_euclid(7);
                let mut days = by_day.split(',').map(|day| weekday_index(day).map(rolled)).collect::<Option<Vec<_>>>()?;
                // The weeks roll along, or a date could end up in a week the interval leaves out.
                let week_start = rolled(part(rule, "WKST").map_or(Some(0), weekday_index)?);
                let date = date + TimeDelta::days(roll);
                let from = weekday(date);
                let mut weeks = (week_of(target, week_start) - week_of(date, week_start)).num_weeks();
                let known = days.contains(&to);
                let merges = known && from != to;
                if known {
                    days.retain(|day| !merges || *day != from);
                    // The other weeks already have this day, so only a week without the series matters.
                    weeks %= part(rule, "INTERVAL").and_then(|n| n.parse().ok()).unwrap_or(1);
                } else {
                    days.iter_mut().filter(|day| **day == from).for_each(|day| *day = to);
                }
                days.sort_unstable();
                let by_day = days.iter().map(|day| WEEKDAYS[*day as usize]).collect::<Vec<_>>().join(",");
                Some(Self::Weekly { by_day, from, to, weeks, week_start, merges, roll })
            }
            "MONTHLY" => {
                let (n, name) = by_day.split_at_checked(by_day.len().checked_sub(2)?)?;
                weekday_index(name)?;
                let n: i64 = n.parse().ok()?;
                let nth = i64::from(target.day0() / 7 + 1);
                let last = (target + Days::new(7)).month() != target.month();
                let n = if last && (n < 0 || nth > 4) { -1 } else { nth };
                let months = (target.year() - date.year()) * 12 + target.month0() as i32 - date.month0() as i32;
                Some(Self::Monthly { by_day: format!("{n}{}", WEEKDAYS[to as usize]), n, to, months })
            }
            _ => None,
        }
    }

    fn day(&self, day: NaiveDate) -> Option<NaiveDate> {
        match *self {
            Self::Weekly { from, to, weeks, week_start, roll, .. } => {
                let day = day + TimeDelta::days(roll);
                let kept = if weekday(day) == from { to } else { weekday(day) };
                Some(week_of(day, week_start) + TimeDelta::days(weeks * 7 + (kept - week_start).rem_euclid(7)))
            }
            Self::Monthly { n, to, months, .. } => nth_weekday(add_months(day.with_day(1)?, months)?, n, to),
        }
    }

    fn apply(&self, event: &Event, mut next: Event, key: &str, target: &crate::When) -> Result<Event, Error> {
        let (when, rule) = (&event.details.when, event.rule.as_deref().ok_or(Error::InvalidRule)?);
        let time = target.start().time();
        let moved = |start: NaiveDateTime| self.day(start.date()).map(|day| day.and_time(time)).ok_or(Error::InvalidTime);
        let series = Series::new(when, rule)?;
        let ends = part(rule, "COUNT").or(part(rule, "UNTIL")).is_some();
        let starts = series.starts().take(if ends { usize::MAX } else { DATES }).map(moved).collect::<Result<BTreeSet<_>, _>>()?;
        // A later day of the first week can become its first one.
        let (first, last) = (*starts.first().ok_or(Error::InvalidRule)?, *starts.last().ok_or(Error::InvalidRule)?);

        next.exceptions.retain(|e| e.original != key || e.details.is_none());
        if let Self::Weekly { from, merges: true, roll, .. } = *self {
            // The date they were about gave way to the one that is there already.
            next.exceptions.retain(|e| when.parse_key(&e.original).is_ok_and(|start| weekday(start.date() + TimeDelta::days(roll)) != from));
        }
        for exception in &mut next.exceptions {
            exception.original = target.key(moved(when.parse_key(&exception.original)?)?);
        }
        if matches!(self, Self::Weekly { merges: true, .. }) {
            // What was cancelled or moved away there must not swallow the date dropped onto it.
            let here = target.key(target.start());
            next.exceptions.retain(|e| e.original != here || e.details.as_ref().is_some_and(|d| d.when.start().date() == target.start().date()));
        }
        next.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
        next.details.when = target.starting(first);

        let by_day = match self {
            Self::Weekly { by_day, .. } | Self::Monthly { by_day, .. } => by_day,
        };
        let mut rule = rule.split(';').map(|p| if p.starts_with("BYDAY=") { format!("BYDAY={by_day}") } else { p.to_owned() }).collect::<Vec<_>>().join(";");
        if let Self::Weekly { week_start, roll, .. } = *self && roll != 0 && part(&rule, "INTERVAL").is_some() {
            rule = with_part(&rule, "WKST", WEEKDAYS[week_start as usize]);
        }
        if let Some(until) = part(&rule, "UNTIL") {
            let until = match Until::parse(until, when)? {
                Until::Time(_) => Until::Time(last),
                Until::Day(day) => {
                    let shifted = match *self {
                        Self::Weekly { weeks, roll, .. } => day + TimeDelta::days(weeks * 7 + roll),
                        Self::Monthly { months, .. } => add_months(day, months).ok_or(Error::InvalidTime)?,
                    };
                    Until::Day(shifted.max(last.date()))
                }
            };
            rule = with_part(&rule, "UNTIL", &until.write(&next.details.when)?);
        }
        if let Self::Weekly { week_start, .. } = *self {
            // The first and the last week need not be full, and the new weekdays can add dates there that nobody moved.
            let endless = rule.split(';').filter(|p| !p.starts_with("COUNT=")).collect::<Vec<_>>().join(";");
            let stop = if ends { last } else { (week_of(first.date(), week_start) + Days::new(6)).and_time(time) };
            let named: Vec<_> = Series::new(&next.details.when, &endless)?.starts().take_while(|start| *start <= stop).collect();
            if part(&rule, "COUNT").is_some() {
                rule = with_part(&rule, "COUNT", &named.len().to_string());
            }
            next.exceptions.extend(named.iter().filter(|start| !starts.contains(start)).map(|start| Exception { original: target.key(*start), details: None }));
            next.exceptions.sort_by(|a, b| a.original.cmp(&b.original));
        }
        next.rule = Some(rule);
        from_first_date(next)
    }
}

fn week_of(day: NaiveDate, week_start: i64) -> NaiveDate {
    day - TimeDelta::days((weekday(day) - week_start).rem_euclid(7))
}
fn add_months(day: NaiveDate, months: i32) -> Option<NaiveDate> {
    let by = Months::new(months.unsigned_abs());
    if months < 0 { day.checked_sub_months(by) } else { day.checked_add_months(by) }
}

/// Where a series has to start so that a new rule includes `target`, the date it was chosen on.
fn first_with(rule: &str, start: NaiveDateTime, target: NaiveDateTime) -> Option<NaiveDateTime> {
    // The rule is not checked yet.
    let interval = part(rule, "INTERVAL").map_or(Some(1), |n| n.parse::<u16>().ok()).filter(|n| *n > 0).map(i32::from)?;
    let (from, to) = (start.date(), target.date());
    if !rule.split(';').all(is_plain) || to < from {
        return None;
    }
    let after = |period: i32| from + TimeDelta::days((to - from).num_days() % i64::from(period));
    let day = match (part(rule, "FREQ")?, part(rule, "BYDAY")) {
        ("DAILY", None) => after(interval),
        ("WEEKLY", None) => after(7 * interval),
        ("WEEKLY", Some(_)) => {
            let week_start = part(rule, "WKST").map_or(Some(0), weekday_index)?;
            let week = week_of(from, week_start);
            (week + TimeDelta::weeks((week_of(to, week_start) - week).num_weeks() % i64::from(interval))).max(from)
        }
        (freq @ ("MONTHLY" | "YEARLY"), by_day) if by_day.is_none() || freq == "MONTHLY" => {
            let period = if freq == "YEARLY" { 12 * interval } else { interval };
            let (first, last) = (months_of(start), months_of(target));
            let day = if by_day.is_some() { 1 } else { to.day() };
            let mut months = (first + (last - first) % period..=last).step_by(period as usize);
            let days = months.find_map(|month| {
                let day = NaiveDate::from_ymd_opt(month.div_euclid(12), month.rem_euclid(12) as u32 + 1, day)?;
                (by_day.is_some() || day >= from).then_some(day)
            });
            days?.max(from)
        }
        _ => return None,
    };
    Some(day.and_time(start.time()))
}

fn months_of(time: NaiveDateTime) -> i32 {
    time.year() * 12 + time.month0() as i32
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
