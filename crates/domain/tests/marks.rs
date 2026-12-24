//! Colour, free, private, tasks and zones.
mod common;
use chrono::{DateTime, Utc};
use common::*;
use domain::{Edit, Error, Event, Scope, Task, When, change, create, expand, merge, reminders, validate};
use uuid::Uuid;

const NEW: Uuid = Uuid::from_u128(7);

fn edit(event: &Event) -> Edit {
    Edit { details: event.details.clone(), rule: event.rule.clone(), calendar_id: event.calendar_id, task: event.task.clone(), call: event.call, own_zone: false }
}
fn task(planned: bool) -> Event {
    Event { task: Some(Task { done: false, planned, due: Some(day("2026-12-24")), minutes: 30 }), ..timed("2026-12-23T09:00", "2026-12-23T09:30", None) }
}
fn shown(event: &Event) -> Vec<domain::Occurrence> {
    expand(event, day("2026-12-01"), day("2027-01-01"), "Europe/Berlin").unwrap()
}

#[test]
fn occurrences_carry_the_marks() {
    let mut event = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    (event.details.color, event.details.free, event.details.private) = (Some("red".into()), true, true);
    let o = &shown(&event)[0];
    assert_eq!((o.color.as_deref(), o.free, o.private, o.done), (Some("red"), true, true, None));
}

#[test]
fn a_colour_for_all_dates_reaches_changed_ones_and_leaves_their_title() {
    let series = timed("2026-12-21T09:00", "2026-12-21T10:00", Some("FREQ=DAILY;COUNT=3"));
    let mut one = edit(&series);
    one.details.title = "Other".into();
    one.details.when = When::timed("2026-12-22T09:00", "2026-12-22T10:00", "Europe/Berlin").unwrap();
    let series = change(&series, Some("2026-12-22T09:00"), Scope::This, one, NEW).unwrap().upsert.remove(0);
    let mut all = edit(&series);
    all.details.color = Some("red".into());
    let series = change(&series, Some("2026-12-21T09:00"), Scope::All, all, NEW).unwrap().upsert.remove(0);
    let seen: Vec<_> = shown(&series).into_iter().map(|o| (o.title.expose().to_owned(), o.color)).collect();
    assert!(seen.iter().all(|(_, color)| color.as_deref() == Some("red")));
    assert!(seen.iter().any(|(title, _)| title == "Other"));
}

#[test]
fn marks_merge_one_by_one() {
    let base = task(true);
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    mine.details.color = Some("red".into());
    mine.task.as_mut().unwrap().done = true;
    (theirs.details.free, theirs.details.private) = (true, true);
    let merged = merge(Some(&base), Some(&mine), Some(&theirs));
    let event = merged.event.unwrap();
    assert!(!merged.conflict);
    assert_eq!((event.details.color.as_deref(), event.details.free, event.details.private, event.task.unwrap().done), (Some("red"), true, true, true));
}

#[test]
fn only_planned_tasks_are_on_the_calendar_and_done_ones_do_not_remind() {
    let window = ("2026-12-01T00:00:00Z".parse::<DateTime<Utc>>().unwrap(), "2027-01-01T00:00:00Z".parse().unwrap());
    let count = |event: &Event| (shown(event).len(), reminders(event, window.0, window.1, "Europe/Berlin").unwrap().len());
    let mut event = task(true);
    event.details.reminders = vec![10];
    assert_eq!((count(&event), shown(&event)[0].done), ((1, 1), Some(false)));
    event.task.as_mut().unwrap().done = true;
    assert_eq!(count(&event), (1, 0));
    event.task.as_mut().unwrap().planned = false;
    assert_eq!(count(&event), (0, 0));
}

#[test]
fn bad_marks_are_refused() {
    let mut color = timed("2026-12-23T09:00", "2026-12-23T10:00", None);
    color.details.color = Some("url(x)".into());
    assert_eq!(validate(&color), Err(Error::InvalidMark));
    let mut long = task(false);
    long.task.as_mut().unwrap().minutes = 0;
    assert_eq!(validate(&long), Err(Error::InvalidMark));
    let repeating = Event { rule: Some("FREQ=DAILY".into()), ..task(true) };
    assert_eq!(validate(&repeating), Err(Error::InvalidRule));
}

#[test]
fn a_chosen_zone_stays_and_a_shown_one_does_not() {
    let event = create(Edit { own_zone: true, ..edit(&timed("2026-12-23T09:00", "2026-12-23T10:00", None)) }, NEW).unwrap().upsert.remove(0);
    let mut tokyo = edit(&event);
    tokyo.details.when = When::timed("2026-12-23T18:00", "2026-12-23T19:00", "Asia/Tokyo").unwrap();
    let zone = |edit: Edit| match change(&event, None, Scope::All, edit, NEW).unwrap().upsert.remove(0).details.when {
        When::Timed { start, tz, .. } => (start.format("%H:%M").to_string(), tz),
        When::AllDay { .. } => unreachable!(),
    };
    assert_eq!(zone(tokyo.clone()), ("10:00".into(), "Europe/Berlin".into()));
    assert_eq!(zone(Edit { own_zone: true, ..tokyo }), ("18:00".into(), "Asia/Tokyo".into()));
}

#[test]
fn events_saved_before_the_marks_existed_still_read() {
    let old = r#"{"id":"00000000-0000-0000-0000-000000000001","calendarId":"00000000-0000-0000-0000-000000000009","title":"x","when":{"kind":"allDay","start":"2026-12-23","end":"2026-12-24"},"rule":null}"#;
    let event: Event = serde_json::from_str(old).unwrap();
    assert_eq!((event.details.color, event.details.free, event.details.private, event.task), (None, false, false, None));
}

#[test]
fn a_moment_reads_differently_in_another_zone() {
    let kolkata = |time| domain::convert(time, "Europe/Berlin", "Asia/Kolkata").unwrap();
    assert_eq!((kolkata("2026-12-23T20:00"), kolkata("2026-07-01T20:00")), ("2026-12-24T00:30".into(), "2026-07-01T23:30".into()));
    assert_eq!(domain::convert("2026-12-23T20:00", "Europe/Berlin", "Mars/Base"), Err(Error::UnknownZone));
}

#[test]
fn ticking_off_and_another_length_do_not_conflict() {
    let base = task(true);
    let (mut mine, mut theirs) = (base.clone(), base.clone());
    mine.task.as_mut().unwrap().done = true;
    theirs.task.as_mut().unwrap().minutes = 90;
    let merged = domain::merge(Some(&base), Some(&mine), Some(&theirs));
    let task = merged.event.unwrap().task.unwrap();
    assert_eq!((merged.conflict, task.done, task.minutes), (false, true, 90));
}
